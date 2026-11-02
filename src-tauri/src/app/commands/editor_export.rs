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
    let requested_quality = match quality.as_str() {
        "standard" => kelios_encode::EditorExportQuality::Standard,
        "high" => kelios_encode::EditorExportQuality::High,
        "original" => kelios_encode::EditorExportQuality::Original,
        _ => return Ok(OpResult::err("invalid export quality")),
    };
    if let Err(error) = normalize_export_quality(requested_quality, access) { return Ok(OpResult::err(error)); }
    let mut session = {
        let _mutation = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(session) => session,
            None => return Ok(OpResult::err("no editor project is open")),
        }
    };
    let saved_render_project = session.project.clone();
    if !session.project.has_timeline_content() || session.project.duration_ticks==0 {
        return Ok(OpResult::err("Your timeline is empty. Add media or audio before exporting."));
    }
    if let Err(error) = prepare_export_features(&mut session.project, access, free_compatible.unwrap_or(false)) {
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
    let directory = app.path().video_dir().ok().filter(|path|path.is_dir())
        .or_else(||output_path.parent().map(std::path::Path::to_path_buf));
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
    // Choosing a destination is not a running render. Reserve the job only
    // after a destination is selected; the worker keeps this project snapshot.
    let access = native_feature_access(&app).await;
    let quality = match normalize_export_quality(requested_quality, access) {
        Ok(quality) => quality,
        Err(error) => return Ok(OpResult::err(error)),
    };
    session.project = saved_render_project;
    if let Err(e) = prepare_export_features(&mut session.project,access,free_compatible.unwrap_or(false)) { return Ok(OpResult::err(e)); }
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
            if let Err(ref err) = result {
                record_release_error(err);
            }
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

fn normalize_export_quality(quality: kelios_encode::EditorExportQuality, _access: feature_policy::FeatureAccess) -> Result<kelios_encode::EditorExportQuality, &'static str> {
    use kelios_encode::EditorExportQuality as Quality;
    Ok(match quality { Quality::FreeStandard => Quality::Standard, other => other })
}

// Retain the old IPC argument for older clients; never downgrade saved effects.
fn prepare_export_features(_project: &mut ProjectManifest, _access: feature_policy::FeatureAccess, _free_compatible: bool) -> Result<(), &'static str> {
    Ok(())
}

#[cfg(test)]
mod editor_export_status_tests {
    use super::*;
    #[test]
    fn every_export_quality_is_available_and_legacy_requests_keep_effects() {
        use kelios_encode::EditorExportQuality as Q;
        let access = feature_policy::FeatureAccess::default();
        for quality in [Q::Standard, Q::High, Q::Original] {
            assert_eq!(normalize_export_quality(quality, access), Ok(quality));
        }
        assert_eq!(normalize_export_quality(Q::FreeStandard, access), Ok(Q::Standard));
        let mut project = ProjectManifest::new("owned-project", 2.0, 30);
        project.cursor_size_percent = 175;
        let original = project.clone();
        for legacy in [false, true] {
            prepare_export_features(&mut project, access, legacy).unwrap();
            assert_eq!(project, original);
        }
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
