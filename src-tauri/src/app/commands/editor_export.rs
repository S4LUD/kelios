fn editor_export_status(
    task: Option<&EditorExportTask>,
    active_source: Option<&str>,
) -> EditorExportStatus {
    let Some(task) = task else {
        return EditorExportStatus {
            state: "idle",
            progress_milli: 0,
            destination: None,
            error: None,
        };
    };
    let outcome = task.outcome.lock().unwrap();
    if active_source != Some(task.source_path.as_str()) {
        return EditorExportStatus {
            state: if outcome.is_none() { "busy_other" } else { "idle" },
            progress_milli: 0,
            destination: None,
            error: None,
        };
    }
    let (state, error) = match outcome.as_ref() {
        None => ("running", None),
        Some(Ok(())) => ("completed", None),
        Some(Err(error)) if error == "export canceled" => ("canceled", None),
        Some(Err(error)) => ("failed", Some(error.clone())),
    };
    EditorExportStatus {
        state,
        progress_milli: task.progress_milli.load(Ordering::Acquire).min(1_000),
        destination: Some(task.destination.clone()),
        error,
    }
}

#[tauri::command]
fn get_editor_export_status(state: State<AppState>) -> EditorExportStatus {
    let active_source = state
        .10
        .lock()
        .unwrap()
        .as_ref()
        .map(|session| session.output_path.clone());
    editor_export_status(
        state.14.lock().unwrap().as_ref(),
        active_source.as_deref(),
    )
}

#[tauri::command]
fn cancel_editor_export(state: State<AppState>) -> OpResult<()> {
    let exports = state.14.lock().unwrap();
    let Some(task) = exports.as_ref() else {
        return OpResult::err("no editor export is active");
    };
    if task.outcome.lock().unwrap().is_some() {
        return OpResult::err("editor export has already finished");
    }
    task.cancel.store(true, Ordering::Release);
    OpResult::ok(())
}

#[tauri::command]
async fn start_editor_export(
    quality: String,
    free_compatible: Option<bool>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
) -> Result<OpResult<EditorExportStatus>, String> {
    if !editor_proposal_caller_allowed(&window) { return Ok(OpResult::err("Trusted editor required.")); }
    let access = native_feature_access(&app).await;
    let quality = match quality.as_str() {
        "standard" => kelios_encode::EditorExportQuality::Standard,
        "high" => kelios_encode::EditorExportQuality::High,
        "original" => kelios_encode::EditorExportQuality::Original,
        _ => return Ok(OpResult::err("invalid export quality")),
    };
    let mut quality = match quality {
        kelios_encode::EditorExportQuality::High => { if let Err(e) = access.require(licensing::policy::Feature::HighExport) { return Ok(OpResult::err(e)); } quality },
        kelios_encode::EditorExportQuality::Original => { if let Err(e) = access.require(licensing::policy::Feature::SourceExport) { return Ok(OpResult::err(e)); } quality },
        _ if !access.high_export => kelios_encode::EditorExportQuality::FreeStandard,
        _ => quality,
    };
    let mut session = {
        let _mutation = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(session) => session,
            None => return Ok(OpResult::err("no editor project is open")),
        }
    };
    let saved_render_project = session.project.clone();
    if let Err(error) = prepare_licensed_export(&mut session.project, access, free_compatible.unwrap_or(false)) {
        return Ok(OpResult::err(error));
    }
    if state
        .14
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|task| task.outcome.lock().unwrap().is_none())
    {
        return Ok(OpResult::err("an editor export is already running"));
    }
    let output_path = std::path::PathBuf::from(&session.output_path);
    let directory = output_path.parent().map(std::path::Path::to_path_buf);
    let suggested = format!("{}-edited.mp4", session.project.project_id);
    let destination = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("MP4 video", &["mp4"])
            .set_file_name(&suggested);
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }
        dialog.save_file()
    })
    .await
    .map_err(|error| format!("export dialog failed: {error}"))?;
    let Some(mut destination) = destination else {
        return Ok(OpResult::ok(EditorExportStatus {
            state: "idle",
            progress_milli: 0,
            destination: None,
            error: None,
        }));
    };
    // Choosing a destination is not a running render. Re-authorize immediately
    // before reserving the job; once reserved, the worker keeps this snapshot.
    let access = native_feature_access(&app).await;
    match quality {
        kelios_encode::EditorExportQuality::High => if let Err(e) = access.require(licensing::policy::Feature::HighExport) { return Ok(OpResult::err(e)); },
        kelios_encode::EditorExportQuality::Original => if let Err(e) = access.require(licensing::policy::Feature::SourceExport) { return Ok(OpResult::err(e)); },
        kelios_encode::EditorExportQuality::Standard if !access.high_export => quality = kelios_encode::EditorExportQuality::FreeStandard,
        _ => {},
    }
    session.project = saved_render_project;
    if let Err(e) = prepare_licensed_export(&mut session.project,access,free_compatible.unwrap_or(false)) { return Ok(OpResult::err(e)); }
    if !destination
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
    {
        destination.set_extension("mp4");
    }
    if let Err(error) = protect_active_recording_path(&destination) { return Ok(OpResult::err(error)); }
    let cancel = Arc::new(AtomicBool::new(false));
    let progress_milli = Arc::new(AtomicU64::new(0));
    let outcome = Arc::new(Mutex::new(None));
    let task = EditorExportTask {
        cancel: cancel.clone(),
        progress_milli: progress_milli.clone(),
        outcome: outcome.clone(),
        source_path: session.output_path.clone(),
        destination: destination.to_string_lossy().into_owned(),
    };
    {
        // Reserve under the same lock as deletion so a batch cannot remove
        // assets between its export check and this job's startup.
        let _mutation = state.20.lock().unwrap();
        if state.14.lock().unwrap().as_ref().is_some_and(|task| task.outcome.lock().unwrap().is_none()) {
            return Ok(OpResult::err("an editor export is already running"));
        }
        if !std::path::Path::new(&session.output_path).exists()
            || session.asset_paths.iter().any(|asset| !std::path::Path::new(&asset.path).is_file()) {
            return Ok(OpResult::err("The export source is no longer available. Refresh Projects and try again."));
        }
        *state.14.lock().unwrap() = Some(task.clone());
    }
    let worker_outcome = outcome.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("kelios-editor-export".into())
        .spawn(move || {
            let request = kelios_encode::EditorExportRequest {
                project: session.project,
                assets: session
                    .asset_paths
                    .into_iter()
                    .map(|asset| (asset.asset_id, std::path::PathBuf::from(asset.path)))
                    .collect(),
                destination,
                quality,
            };
            let control = kelios_encode::EditorExportControl {
                cancel,
                progress_milli,
            };
            let result = kelios_encode::export_editor_project(request, control)
                .map_err(|error| format!("{error:#}"));
            *outcome.lock().unwrap() = Some(result);
        })
    {
        *worker_outcome.lock().unwrap() = Some(Err(format!(
            "could not start export worker: {error}"
        )));
        return Ok(OpResult::err("could not start export worker"));
    }
    Ok(OpResult::ok(editor_export_status(
        Some(&task),
        Some(&task.source_path),
    )))
}

fn prepare_licensed_export(project: &mut ProjectManifest, access: licensing::policy::FeatureAccess, free_compatible: bool) -> Result<(), &'static str> {
    use licensing::policy::Feature;
    let zoom = project.auto_zoom.is_some() || !project.zoom_overrides.is_empty();
    let cursor = project.cursor_size_percent != kelios_project::default_cursor_size_percent();
    let camera = project.tracks.iter().filter(|track| track.kind == TrackKind::Camera).flat_map(|track| &track.clips).any(|clip| clip.visual.mask != kelios_project::VisualMask::Circle);
    if !free_compatible {
        if zoom { access.require(Feature::SmartZoom)?; }
        if cursor { access.require(Feature::AdvancedCursor)?; }
        if camera { access.require(Feature::AdvancedCamera)?; }
        return Ok(());
    }
    // The caller explicitly selected this render-only alternative. The saved
    // project, edits, generated media, raw assets and history are untouched.
    if !access.smart_zoom { project.auto_zoom = None; project.zoom_overrides.clear(); }
    if !access.advanced_cursor { project.cursor_size_percent = kelios_project::default_cursor_size_percent(); }
    if !access.advanced_camera { project.set_camera_mask(kelios_project::VisualMask::Circle); }
    Ok(())
}

#[cfg(test)]
mod editor_export_status_tests {
    use super::*;
    #[test]
    fn phase4_reopen_pro_project_free_export_preserves_files_and_has_no_watermark() {
        use kelios_encode::{EditorExportControl, EditorExportQuality, EditorExportRequest};
        let root = std::env::temp_dir().join(format!("kelios-licensing-export-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let _cleanup = Cleanup(root.clone());
        let source = root.join("screen.mp4");
        let ffmpeg = std::env::var_os("KELIOS_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
        let command = || {
            let mut command = std::process::Command::new(&ffmpeg);
            #[cfg(windows)] {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x0800_0000);
            }
            command
        };
        assert!(command().args(["-v","error","-f","lavfi","-i","color=c=blue:s=320x180:r=30","-t","0.4","-c:v","libx264","-pix_fmt","yuv420p","-y"])
            .arg(&source).status().unwrap().success());
        let mut original = ProjectManifest::new("owned-pro-project",0.4,30);
        original.add_recording_track(TrackKind::Screen,"screen.mp4");
        original.add_recording_track(TrackKind::Camera,"screen.mp4");
        original.cursor_size_percent = 175;
        original.auto_zoom = kelios_project::AutoZoomPlan::generate(Default::default(), &[kelios_project::InteractionEvent {
            at_ticks:100_000,kind:kelios_project::InteractionKind::Click,x:5000,y:5000,cursor:Default::default()
        }], original.duration_ticks);
        assert!(original.auto_zoom.is_some());
        original.validate().unwrap();
        let manifest = root.join("project.json");
        let bytes = kelios_project::encode_manifest(&original).unwrap();
        std::fs::write(&manifest,&bytes).unwrap();
        let media_before = std::fs::read(&source).unwrap();
        let (_,reopened) = read_editor_project(&root).unwrap();
        assert_eq!(reopened,original);
        let mut render = reopened.clone();
        let free = licensing::policy::FeatureAccess::default();
        assert!(prepare_licensed_export(&mut render,free,false).is_err());
        prepare_licensed_export(&mut render,free,true).unwrap();
        assert!(render.auto_zoom.is_none());
        assert_eq!(render.cursor_size_percent,100);
        assert!(render.tracks.iter().filter(|track|track.kind==TrackKind::Camera).all(|track|track.clips.iter().all(|clip|clip.visual.mask==kelios_project::VisualMask::Circle)));
        let destination=root.join("free.mp4");
        kelios_encode::export_editor_project(EditorExportRequest {
            project:render, assets:vec![("asset-screen".into(),source.clone()),("asset-camera".into(),source.clone())],
            destination:destination.clone(),quality:EditorExportQuality::FreeStandard,
        },EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=kelios_encode::probe_media(&destination).unwrap();
        assert!(probe.width.unwrap()<=1280 && probe.height.unwrap()<=720);
        let pixels=command().args(["-v","error","-i"]).arg(&destination)
            .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(pixels.status.success());
        assert!(!pixels.stdout.is_empty());
        // The synthetic source is blue everywhere. A watermark would introduce
        // differently colored pixels into this otherwise unmodified Free frame.
        assert!(pixels.stdout.chunks_exact(3).all(|rgb|rgb[0]<20 && rgb[1]<20 && rgb[2]>220));
        assert_eq!(std::fs::read(&manifest).unwrap(),bytes);
        assert_eq!(std::fs::read(&source).unwrap(),media_before);
        assert_eq!(read_editor_project(&root).unwrap().1,original);
    }
    #[test]
    fn free_export_is_explicit_and_does_not_modify_saved_effects() {
        let mut original = ProjectManifest::new("owned-project",2.0,30);
        original.cursor_size_percent = 175;
        let before = original.clone();
        let free = licensing::policy::FeatureAccess::default();
        let mut render = original.clone();
        assert!(prepare_licensed_export(&mut render,free,false).is_err());
        prepare_licensed_export(&mut render,free,true).unwrap();
        assert_eq!(render.cursor_size_percent,100);
        assert_eq!(original,before);
        assert_eq!(render.assets,original.assets);
        assert_eq!(render.tracks,original.tracks);
    }

    fn task(outcome: Option<Result<(), String>>) -> EditorExportTask {
        EditorExportTask {
            cancel: Arc::new(AtomicBool::new(false)),
            progress_milli: Arc::new(AtomicU64::new(1_000)),
            outcome: Arc::new(Mutex::new(outcome)),
            source_path: String::from("project-a"),
            destination: String::from("project-a-export.mp4"),
        }
    }

    #[test]
    fn completed_export_is_hidden_from_another_project() {
        let export = task(Some(Ok(())));
        let status = editor_export_status(Some(&export), Some("project-b"));
        assert_eq!(status.state, "idle");
        assert!(status.destination.is_none());
    }

    #[test]
    fn running_export_blocks_another_project_without_leaking_its_path() {
        let export = task(None);
        let status = editor_export_status(Some(&export), Some("project-b"));
        assert_eq!(status.state, "busy_other");
        assert!(status.destination.is_none());
    }
}
