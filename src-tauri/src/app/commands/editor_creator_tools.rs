#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredBrandPreset {
    id: String,
    preset: kelios_project::BrandPreset,
}
static BRAND_EXPORT_PREFERENCE: Mutex<Option<(String, String)>> = Mutex::new(None);
static CLEANUP_REVIEW: Mutex<Option<(EditorRevision, Vec<kelios_project::CleanupCandidate>)>> =
    Mutex::new(None);
static CLEANUP_SCAN_CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
#[tauri::command]
fn cancel_editor_cleanup(window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Some(cancel) = CLEANUP_SCAN_CANCEL.lock().unwrap().as_ref() {
        cancel.store(true, Ordering::Release);
    }
    OpResult::ok(())
}
#[tauri::command]
fn get_brand_export_quality(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Option<String>> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let state = app.state::<AppState>();
    let session = state.10.lock().unwrap();
    let preference = BRAND_EXPORT_PREFERENCE.lock().unwrap();
    OpResult::ok(session.as_ref().and_then(|s| {
        preference
            .as_ref()
            .filter(|(id, _)| id == &s.edit_revision.session_id)
            .map(|(_, quality)| quality.clone())
    }))
}
fn creator_preset_directory(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let root = app
        .path()
        .app_config_dir()
        .map_err(|_| "Configuration folder is unavailable.")?
        .join("creator-presets");
    std::fs::create_dir_all(&root).map_err(|_| "Could not create the presets folder.")?;
    if editor_is_link(
        &std::fs::symlink_metadata(&root).map_err(|_| "Presets folder is unavailable.")?,
    ) {
        return Err("Linked presets folders are not supported.".into());
    }
    root.canonicalize()
        .map_err(|_| "Presets folder is unavailable.".into())
}
fn creator_preset_path(app: &tauri::AppHandle, id: &str) -> Result<PathBuf, String> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| "Invalid preset identifier.")?;
    Ok(creator_preset_directory(app)?.join(format!("{id}.json")))
}
fn read_creator_preset(path: &Path) -> Result<StoredBrandPreset, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| "Preset is unavailable.")?;
    if editor_is_link(&metadata) || !metadata.is_file() || metadata.len() > 64 * 1024 {
        return Err("Invalid preset file.".into());
    }
    let stored: StoredBrandPreset =
        serde_json::from_slice(&std::fs::read(path).map_err(|_| "Could not read preset.")?)
            .map_err(|_| "Invalid preset file.")?;
    stored.preset.validate()?;
    Ok(stored)
}
#[tauri::command]
async fn list_brand_presets(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Vec<StoredBrandPreset>> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let root = match creator_preset_directory(&app) {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        let entries = match std::fs::read_dir(root) {
            Ok(e) => e,
            Err(_) => return OpResult::err("Could not list presets."),
        };
        let mut result = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(preset) = read_creator_preset(&path) {
                if path.file_stem().and_then(|s| s.to_str()) == Some(preset.id.as_str()) {
                    result.push(preset);
                }
            }
        }
        result.sort_by(|a, b| a.preset.name.cmp(&b.preset.name));
        OpResult::ok(result)
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not list presets."))
}
#[tauri::command]
async fn save_brand_preset(
    name: String,
    quality: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<String> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let _coordinator = state.20.lock().unwrap();
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("Open a project first.");
        };
        if let Err(e) = expected_revision.require_current(&current.edit_revision) {
            return OpResult::err(e);
        }
        let preset = match kelios_project::BrandPreset::capture(
            name.trim().into(),
            &current.project,
            quality,
        ) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        let id = uuid::Uuid::new_v4().to_string();
        let path = match creator_preset_path(&app, &id) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        let bytes = match serde_json::to_vec(&StoredBrandPreset {
            id: id.clone(),
            preset,
        }) {
            Ok(b) => b,
            Err(_) => return OpResult::err("Could not encode preset."),
        };
        let temporary = path.with_extension("pending");
        let result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&temporary, &path)
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(temporary);
            return OpResult::err("Could not save preset.");
        }
        OpResult::ok(id)
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not save preset."))
}
#[tauri::command]
async fn delete_brand_preset(
    id: String,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let path = match creator_preset_path(&app, &id) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        if let Err(e) = read_creator_preset(&path) {
            return OpResult::err(e);
        }
        match std::fs::remove_file(path) {
            Ok(()) => OpResult::ok(()),
            Err(_) => OpResult::err("Could not delete preset."),
        }
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not delete preset."))
}
#[tauri::command]
async fn apply_brand_preset(
    id: String,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    let access = native_feature_access(&app).await;
    if let Err(e) = access.require(licensing::policy::Feature::CreatorTools) {
        return OpResult::err(e);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let path = match creator_preset_path(&app, &id) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        let stored = match read_creator_preset(&path) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        if stored.preset.cursor_size_percent != 100 {
            if let Err(e) = access.require(licensing::policy::Feature::AdvancedCursor) {
                return OpResult::err(e);
            }
        }
        if stored.preset.camera_mask != kelios_project::VisualMask::Circle {
            if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) {
                return OpResult::err(e);
            }
        }
        let state = app.state::<AppState>();
        let _coordinator = state.20.lock().unwrap();
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("Open a project first.");
        };
        if let Err(e) = expected_revision.require_current(&current.edit_revision) {
            return OpResult::err(e);
        }
        let candidate = match stored.preset.preview(&current.project) {
            Ok(p) => p,
            Err(e) => return OpResult::err(e),
        };
        let revision = match current.edit_revision.next() {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        let output = PathBuf::from(&current.output_path);
        if let Err(e) = persist_editor_candidate(
            &current.project,
            &candidate,
            &mut history,
            format!("Applied preset {}", stored.preset.name),
            |p| persist_editor_project(&app, &output, p),
        ) {
            return OpResult::err(e);
        }
        *state.10.lock().unwrap() = Some(make_revised_editor_session(
            &app,
            output,
            candidate.clone(),
            revision,
        ));
        *BRAND_EXPORT_PREFERENCE.lock().unwrap() = Some((
            current.edit_revision.session_id,
            stored.preset.export_quality,
        ));
        OpResult::ok(EditorEditResult {
            project: candidate,
            can_undo: !history.undo.is_empty(),
            can_redo: !history.redo.is_empty(),
        })
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not apply preset."))
}
#[tauri::command]
async fn get_editor_cleanup(
    expected_revision: EditorRevision,
    track_id: Option<String>,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<Vec<kelios_project::CleanupCandidate>> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    let state = app.state::<AppState>();
    let current = {
        let _coordinator = state.20.lock().unwrap();
        match state.10.lock().unwrap().clone() {
            Some(s) => s,
            None => return OpResult::err("Open a project first."),
        }
    };
    if let Err(e) = expected_revision.require_current(&current.edit_revision) {
        return OpResult::err(e);
    }
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(previous) = CLEANUP_SCAN_CANCEL.lock().unwrap().replace(cancel.clone()) {
        previous.store(true, Ordering::Release);
    }
    tauri::async_runtime::spawn_blocking(move||{
        let result=(||->Result<Vec<kelios_project::CleanupCandidate>,String>{
            let track=current.project.tracks.iter().find(|t|track_id.as_ref().is_some_and(|id|&t.id==id))
                .or_else(||current.project.tracks.iter().find(|t|t.kind==TrackKind::Microphone)).ok_or("Choose a voice audio track for local cleanup analysis.")?;
            if !matches!(track.kind,TrackKind::Microphone|TrackKind::Audio|TrackKind::GeneratedVoice){return Err("Cleanup analyzes voice tracks, not system audio or music.".into());}
            let chunks=kelios_project::caption_chunks(&current.project,&track.id)?;let root=Path::new(&current.output_path).canonicalize().map_err(|_|"Project is unavailable.")?;
            if !root.is_dir(){return Err("Import the recording into a project first.".into());}
            let mut candidates=kelios_project::cleanup_candidates(&current.project).unwrap_or_default().into_iter().filter(|c|c.id.starts_with("repeat-")).collect::<Vec<_>>();
            let ticks=current.project.timebase.ticks_per_second;
            for chunk in chunks {
                {let state=app.state::<AppState>();let active=state.10.lock().unwrap();expected_revision.require_current(&active.as_ref().ok_or("The editor was closed.")?.edit_revision)?;}
                let asset=current.project.assets.iter().find(|a|a.id==chunk.clip.asset_id).ok_or("Audio asset is missing.")?;let path=editor_scoped_path(&root,&asset.relative_path,false)?;
                let mut options=OpenOptions::new();options.read(true);
                #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;options.share_mode(1).custom_flags(0x00200000);}
                let lease=options.open(&path).map_err(|_|"Audio source is busy or unavailable.")?;if editor_is_link(&lease.metadata().map_err(|_|"Audio source is unavailable.")?){return Err("Linked audio sources are not supported.".into());}
                let wav=kelios_encode::extract_analysis_audio_wav(&path,chunk.start as f64/f64::from(ticks),(chunk.end-chunk.start) as f64/f64::from(ticks),&cancel).map_err(|_|"Audio analysis failed.")?;
                for (a,b) in kelios_audio::quiet_voice_ranges(&wav,&cancel).map_err(|_|"Speech assessment failed.")? {
                    let a=chunk.start+(a*f64::from(ticks)).round() as u64;let b=(chunk.start+(b*f64::from(ticks)).round() as u64).min(chunk.end);
                    let start_ticks=chunk.clip.timeline_start_ticks+chunk.clip.timeline_offset_at(a-chunk.clip.source_start_ticks);let end_ticks=chunk.clip.timeline_start_ticks+chunk.clip.timeline_offset_at(b-chunk.clip.source_start_ticks);
                    if end_ticks>start_ticks {candidates.push(kelios_project::CleanupCandidate {id:format!("quiet-{}-{start_ticks}-{end_ticks}",track.id),start_ticks,end_ticks,
                        reason:"Low speech likelihood and quiet audio — may be an intentional pause. Preview before removing.".into(),text:"Local RNNoise voice-activity and amplitude assessment".into()});}
                }
            }
            if cancel.load(Ordering::Acquire){return Err("Cleanup analysis canceled.".into());}
            {let state=app.state::<AppState>();let active=state.10.lock().unwrap();expected_revision.require_current(&active.as_ref().ok_or("The editor was closed.")?.edit_revision)?;}
            candidates.sort_by_key(|c|c.start_ticks);*CLEANUP_REVIEW.lock().unwrap()=Some((expected_revision.clone(),candidates.clone()));Ok(candidates)
        })();match result{Ok(c)=>OpResult::ok(c),Err(e)=>OpResult::err(e)}
    }).await.unwrap_or_else(|_|OpResult::err("Cleanup analysis failed."))
}
#[tauri::command]
async fn apply_editor_cleanup(
    selected: Vec<String>,
    expected_revision: EditorRevision,
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<EditorEditResult> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("Trusted editor required.");
    }
    if let Err(e) = native_feature_access(&app)
        .await
        .require(licensing::policy::Feature::CreatorTools)
    {
        return OpResult::err(e);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let session = match state.10.lock().unwrap().clone() {
            Some(s) => s,
            None => return OpResult::err("Open a project first."),
        };
        if let Err(e) = expected_revision.require_current(&session.edit_revision) {
            return OpResult::err(e);
        }
        let candidates = {
            let review = CLEANUP_REVIEW.lock().unwrap();
            match review.as_ref() {
                Some((revision, candidates)) if revision == &expected_revision => {
                    candidates.clone()
                }
                _ => {
                    return OpResult::err(
                        "Analyze and review this project again before applying cleanup.",
                    );
                }
            }
        };
        let operations = match kelios_project::cleanup_edits(&candidates, &selected) {
            Ok(c) => c,
            Err(e) => return OpResult::err(e),
        };
        let _coordinator = state.20.lock().unwrap();
        let Some(current) = state.10.lock().unwrap().clone() else {
            return OpResult::err("Open a project first.");
        };
        if let Err(e) = expected_revision.require_current(&current.edit_revision) {
            return OpResult::err(e);
        }
        let revision = match current.edit_revision.next() {
            Ok(r) => r,
            Err(e) => return OpResult::err(e),
        };
        let mut candidate = current.project.clone();
        if let Err(e) = candidate.apply_edits(&operations) {
            return OpResult::err(e.to_string());
        }
        let mut history = state.12.lock().unwrap();
        history.ensure_project(&current.output_path);
        let output = PathBuf::from(&current.output_path);
        if let Err(e) = persist_editor_candidate(
            &current.project,
            &candidate,
            &mut history,
            "Reviewed cleanup".into(),
            |p| persist_editor_project(&app, &output, p),
        ) {
            return OpResult::err(e);
        }
        *state.10.lock().unwrap() = Some(make_revised_editor_session(
            &app,
            output,
            candidate.clone(),
            revision,
        ));
        OpResult::ok(EditorEditResult {
            project: candidate,
            can_undo: true,
            can_redo: false,
        })
    })
    .await
    .unwrap_or_else(|_| OpResult::err("Could not apply cleanup."))
}
