#[tauri::command]
async fn get_editor_session(app: tauri::AppHandle) -> Option<EditorSession> {
    tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let snapshot = state.10.lock().unwrap().clone();
        if let Some(session)=snapshot.as_ref(){cleanup_retired_editor_voices(&app,&state,session);}
        snapshot
    }).await.ok().flatten()
}

#[tauri::command]
async fn delete_editor_recording(
    path: String,
    app: tauri::AppHandle,
    _state: State<'_, AppState>,
) -> Result<OpResult<()>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        delete_editor_recording_blocking(path, &app, state)
    }).await.map_err(|error| format!("recording deletion task failed: {error}"))?
}

fn delete_editor_recording_blocking(
    path: String,
    app: &tauri::AppHandle,
    state: State<AppState>,
) -> Result<OpResult<()>, String> {
    let _mutation = state.20.lock().unwrap();
    if recording_blocks_editor_actions(&state) {
        return Ok(OpResult::err(
            "stop the active recording before deleting saved media",
        ));
    }
    let recordings_root = match default_out_dir(&app).canonicalize() {
        Ok(root) => root,
        Err(error) => {
            return Ok(OpResult::err(format!(
                "could not open recordings folder: {error}"
            )))
        }
    };
    let requested = std::path::PathBuf::from(path);
    match requested.symlink_metadata() {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Ok(OpResult::err(
                "symbolic links cannot be deleted from Kelios",
            ))
        }
        Ok(_) => {}
        Err(error) => return Ok(OpResult::err(format!("recording is unavailable: {error}"))),
    }
    let selected = match requested.canonicalize() {
        Ok(path) if path.parent() == Some(recordings_root.as_path()) && path != recordings_root => {
            path
        }
        Ok(_) => {
            return Ok(OpResult::err(
                "only recordings in the Kelios recordings folder can be deleted",
            ))
        }
        Err(error) => return Ok(OpResult::err(format!("recording is unavailable: {error}"))),
    };
    if let Err(error) = protect_active_recording_path(&selected) { return Ok(OpResult::err(error)); }
    if let Some(task) = state.14.lock().unwrap().as_ref() {
        if task.outcome.lock().unwrap().is_none() {
            match deletion_overlaps_running_export(&selected, &task.source_path, &task.destination) {
                Ok(false) => {}
                Ok(true) => return Ok(OpResult::err("Wait for the export to finish before deleting its project or output.")),
                Err(error) => return Ok(OpResult::err(error)),
            }
        }
    }
    let is_project = selected.is_dir() && read_editor_project(&selected).is_ok();
    let is_interrupted = is_interrupted_recording_directory(&selected);
    let is_recording = selected.is_file()
        && selected
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension.to_ascii_lowercase().as_str(), "mp4" | "mkv")
            });
    if !is_project && !is_recording && !is_interrupted {
        return Ok(OpResult::err(
            "selected item is not a Kelios recording or project",
        ));
    }

    let deletes_active = state
        .10
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|session| {
            std::path::PathBuf::from(&session.output_path)
                .canonicalize()
                .ok()
        })
        .is_some_and(|active| active == selected);
    let deletes_completed = state
        .9
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|recording| {
            std::path::PathBuf::from(&recording.output_path)
                .canonicalize()
                .ok()
        })
        .is_some_and(|completed| completed == selected);
    let thumbnail_cache = is_recording
        .then(|| editor_thumbnail_cache_path(&app, &selected).ok())
        .flatten();
    let project_cache = is_recording
        .then(|| combined_cache_path(&app, &selected).ok())
        .flatten();
    let selected_for_deletion = selected.clone();
    match (|| {
        let metadata = selected_for_deletion.symlink_metadata()?;
        if metadata.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "symbolic links cannot be deleted from Kelios",
            ));
        }
        if metadata.is_dir() {
            std::fs::remove_dir_all(selected_for_deletion)
        } else {
            std::fs::remove_file(selected_for_deletion)
        }
    })() {
        Ok(()) => {}
        Err(error) => {
            return Ok(OpResult::err(format!(
                "could not delete recording: {error}"
            )))
        }
    }

    // These are reproducible application caches, not user media.
    if is_recording {
        if let Err(error) = remove_combined_audio_companions(&selected, &recordings_root) {
            eprintln!("Recording deleted, but audio companion cleanup failed: {error}");
        }
    }
    for cache in [thumbnail_cache, project_cache].into_iter().flatten() {
        if cache.is_file() {
            let _ = std::fs::remove_file(cache);
        }
    }
    if deletes_active {
        *state.10.lock().unwrap() = None;
        state.12.lock().unwrap().reset("");
    }
    if deletes_completed {
        *state.9.lock().unwrap() = None;
    }
    Ok(OpResult::ok(()))
}

fn deletion_overlaps_running_export(selected: &std::path::Path, source: &str, destination: &str) -> Result<bool, String> {
    let source = normalize_recording_path(std::path::Path::new(source))
        .map_err(|_| "Could not verify the project used by the running export.".to_owned())?;
    let destination = normalize_recording_path(std::path::Path::new(destination))
        .map_err(|_| "Could not verify the output used by the running export.".to_owned())?;
    Ok(storage_paths_overlap(&source, source.is_dir(), selected) || storage_paths_overlap(&destination, false, selected))
}

#[cfg(test)]
mod project_deletion_export_tests {
    use super::*;
    #[test]
    fn protects_export_source_and_future_destination_but_not_unrelated_projects() {
        let fixture = std::env::temp_dir().join(format!("kelios-delete-export-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&fixture).unwrap();
        let fixture = fixture.canonicalize().unwrap();
        let source = fixture.join("source");
        let unrelated = fixture.join("unrelated");
        std::fs::create_dir(&source).unwrap();
        std::fs::create_dir(&unrelated).unwrap();
        let destination = fixture.join("output.mp4");
        let check = |selected: &std::path::Path| deletion_overlaps_running_export(selected,
            &source.to_string_lossy(), &destination.to_string_lossy()).unwrap();
        assert!(check(&source));
        assert!(check(&destination));
        assert!(check(&fixture));
        assert!(!check(&unrelated));
        assert!(deletion_overlaps_running_export(&unrelated, "missing-parent/unknown", "missing-parent/output").is_err());
        std::fs::remove_dir(unrelated).unwrap();
        std::fs::remove_dir(source).unwrap();
        std::fs::remove_dir(fixture).unwrap();
    }
}

fn validated_editor_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(String::from("project name cannot be empty"));
    }
    if name.chars().count() > 128 {
        return Err(String::from("project name must be 128 characters or fewer"));
    }
    if name == "."
        || name == ".."
        || name.ends_with('.')
        || name.ends_with(' ')
        || name
            .chars()
            .any(|character| character.is_control() || r#"<>:\/|?*"#.contains(character))
    {
        return Err(String::from(
            "project name contains characters that cannot be used in a file name",
        ));
    }
    #[cfg(windows)]
    {
        let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
        let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .and_then(|suffix| suffix.parse::<u8>().ok())
                .is_some_and(|number| (1..=9).contains(&number));
        if reserved {
            return Err(String::from("project name is reserved by Windows"));
        }
    }
    Ok(name.to_owned())
}

#[tauri::command]
async fn rename_editor_project(name: String, app: tauri::AppHandle) -> OpResult<EditorSession> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        rename_editor_project_blocking(name, app.clone(), state)
    }).await {
        Ok(result) => result,
        Err(_) => OpResult::err("project rename failed"),
    }
}

fn rename_editor_project_blocking(
    name: String,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorSession> {
    let _mutation = state.20.lock().unwrap();
    let name = match validated_editor_name(&name) {
        Ok(name) => name,
        Err(error) => return OpResult::err(error),
    };
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let recordings_root = match default_out_dir(&app).canonicalize() {
        Ok(root) => root,
        Err(error) => return OpResult::err(format!("could not open recordings folder: {error}")),
    };
    let source = match std::path::PathBuf::from(&current.output_path).canonicalize() {
        Ok(path) if path.starts_with(&recordings_root) => path,
        Ok(_) => return OpResult::err("project is outside the Kelios recordings folder"),
        Err(error) => return OpResult::err(format!("project is unavailable: {error}")),
    };
    let Some(parent) = source.parent() else {
        return OpResult::err("project path has no parent folder");
    };
    if let Err(error) = recover_editor_transactions(&app, &source) { return OpResult::err(error); }
    if let Err(error) = protect_active_recording_path(&source) { return OpResult::err(error); }
    let mut project = current.project;
    project.project_id = name.clone();

    let destination = if source.is_dir() {
        parent.join(&name)
    } else {
        let Some(extension) = source.extension().and_then(|extension| extension.to_str()) else {
            return OpResult::err("recording has no supported file extension");
        };
        parent.join(format!("{name}.{extension}"))
    };
    if source == destination {
        if let Err(error) = persist_editor_project(&app, &source, &project) {
            return OpResult::err(error);
        }
        let session = make_revised_editor_session(&app, source, project, revision);
        state.12.lock().unwrap().reset(&session.output_path);
        *state.10.lock().unwrap() = Some(session.clone());
        return OpResult::ok(session);
    }
    if destination.exists() {
        return OpResult::err("another recording or project already uses that name");
    }
    if let Err(error) = protect_active_recording_path(&destination) { return OpResult::err(error); }

    if !source.is_dir() {
        let Some(filename) = destination
            .file_name()
            .and_then(|filename| filename.to_str())
        else {
            return OpResult::err("new recording filename is not valid Unicode");
        };
        for asset in &mut project.assets {
            if asset.relative_path
                == source
                    .file_name()
                    .and_then(|filename| filename.to_str())
                    .unwrap_or_default()
            {
                asset.relative_path = filename.to_owned();
            }
        }
    }
    if let Err(error) = std::fs::rename(&source, &destination) {
        return OpResult::err(format!("could not rename project: {error}"));
    }
    if let Err(error) = persist_editor_project(&app, &destination, &project) {
        let _ = std::fs::rename(&destination, &source);
        return OpResult::err(error);
    }

    let session = make_revised_editor_session(&app, destination, project, revision);
    state.12.lock().unwrap().reset(&session.output_path);
    *state.10.lock().unwrap() = Some(session.clone());
    OpResult::ok(session)
}

fn write_editor_project_manifest(
    project_root: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    let manifest_path = project_root.join("project.json");
    let bytes = kelios_project::encode_manifest(project)
        .map_err(|error| format!("could not encode editor project: {error}"))?;
    if bytes.len() as u64 > MAX_EDITOR_MANIFEST_BYTES { return Err("project exceeds the supported manifest size".into()); }
    let temporary = project_root.join(format!("project.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create editor project update: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write editor project update: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush editor project update: {error}"))?;
    drop(file);

    let previous = project_root.join("project.previous.json");
    if previous.exists() {
        std::fs::remove_file(&previous)
            .map_err(|error| format!("could not rotate editor project backup: {error}"))?;
    }
    std::fs::rename(&manifest_path, &previous)
        .map_err(|error| format!("could not back up editor project: {error}"))?;
    if let Err(error) = std::fs::rename(&temporary, &manifest_path) {
        let _ = std::fs::rename(&previous, &manifest_path);
        return Err(format!("could not publish editor project update: {error}"));
    }
    Ok(())
}

fn persist_editor_project(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    protect_active_recording_path(output_path)?;
    let store = editor_transaction_store(app, output_path)?;
    let _lease = store.lock()?;
    store.recover_locked()?;
    let state: State<AppState> = app.state();
    if let Some(active) = state.10.lock().unwrap().as_ref().filter(|s| s.output_path == output_path.to_string_lossy()) {
        if active.manifest_fingerprint != store.manifest_hash()? {
            return Err("project file changed externally; reopen it before saving edits".into());
        }
    }
    project
        .validate()
        .map_err(|error| format!("edited project is invalid: {error}"))?;
    if output_path.is_dir() {
        write_editor_project_manifest(output_path, project)
    } else {
        write_combined_project_cache(app, output_path, project)
    }
}

fn editor_edit_label(operation: &EditOperation) -> String {
    match operation {
        EditOperation::TransformSelection { .. } => String::from("Changed selected clips"),
        EditOperation::SetZoomOverride { .. } => String::from("Changed source zoom"),
        EditOperation::RemoveZoomOverride { .. } => String::from("Restored automatic zoom"),
        EditOperation::PatchCameraLayout { .. } => String::from("Changed camera segment layout"),
        EditOperation::SetDrawingDocument { .. } => String::from("Changed drawings"),
        EditOperation::ResetDrawingDocument { .. } => String::from("Restored original drawings"),
        EditOperation::TrimStart { .. } => String::from("Trimmed clip start"),
        EditOperation::TrimEnd { .. } => String::from("Trimmed clip end"),
        EditOperation::Split { .. } => String::from("Split clip"),
        EditOperation::Move { .. } => String::from("Moved clip"),
        EditOperation::MoveElementToTrack { .. } => String::from("Moved element between tracks"),
        EditOperation::DuplicateElement { .. } => String::from("Duplicated element"),
        EditOperation::DuplicateAudio { .. } => String::from("Duplicated audio clip"),
        EditOperation::DuplicateVideo { .. } => String::from("Duplicated video clip"),
        EditOperation::MoveAudioToTrack { .. } => String::from("Moved audio clip"),
        EditOperation::TrimAudioToVideoEnd { .. } => String::from("Trimmed audio to video end"),
        EditOperation::DeleteClip { .. } => String::from("Deleted clip"),
        EditOperation::DeleteRange { .. } => String::from("Removed timeline range"),
        EditOperation::StitchTrack { .. } => String::from("Closed track gaps"),
        EditOperation::SetCrop { .. } => String::from("Changed clip crop"),
        EditOperation::SetVisual { .. } => String::from("Changed clip appearance"),
        EditOperation::SetAudio { muted, .. } => {
            if *muted {
                String::from("Muted clip audio")
            } else {
                String::from("Changed clip audio")
            }
        }
        EditOperation::SetAudioFades { .. } | EditOperation::PatchAudioFades { .. } => String::from("Changed audio fades"),
        EditOperation::AddAssetToTimeline { .. } => String::from("Added media to timeline"),
        EditOperation::AppendAssetToVideoTrack { .. } => {
            String::from("Added media to video track")
        }
        EditOperation::SetElementVisual { .. } | EditOperation::PatchElementVisual { .. } => String::from("Changed element appearance"),
        EditOperation::SetTransitions { scope, transition } => {
            match (scope, transition.is_some()) {
                (kelios_project::TransitionEditScope::AllCuts { .. }, true) => String::from("Changed transitions at all cuts"),
                (kelios_project::TransitionEditScope::AllCuts { .. }, false) => String::from("Removed transitions at all cuts"),
                (_, true) => String::from("Changed cut transition"),
                (_, false) => String::from("Removed cut transition"),
            }
        }
        EditOperation::SetTransition { transition, .. } => {
            if transition.is_some() {
                String::from("Changed clip transition")
            } else {
                String::from("Removed clip transition")
            }
        }
        EditOperation::SetTrackMuted { muted, .. } => {
            if *muted {
                String::from("Muted track")
            } else {
                String::from("Unmuted track")
            }
        }
        EditOperation::SetTranscriptSegmentText { .. } => {
            String::from("Corrected transcript")
        }
        EditOperation::SetTranscriptWordText { .. } => String::from("Corrected transcript word"),
        EditOperation::SetCaptionsEnabled { enabled } => {
            if *enabled {
                String::from("Showed captions in video")
            } else {
                String::from("Hid captions from video")
            }
        }
        EditOperation::SetCaptionStyle { .. } => String::from("Changed caption style"),
        EditOperation::AddCaption { .. } => String::from("Added caption"),
        EditOperation::RemoveCaption { .. } => String::from("Removed caption"),
        EditOperation::SetCaptionTiming { .. } => String::from("Changed caption timing"),
        EditOperation::UpdateCaption { .. } => String::from("Changed caption"),
        EditOperation::SetVideoAdjustment { property, .. } => format!("Changed video {property:?}"),
        EditOperation::ResetVideoAdjustments => String::from("Reset video adjustments"),
        EditOperation::SetScopedVideoAdjustment {scope,property,..} => format!("Changed {} {property:?}",if matches!(scope,kelios_project::VideoFilterScope::Clip {..}){"clip"}else{"video track"}),
        EditOperation::SetScopedVideoAdjustments {scope,..} => format!("Changed {} look",if matches!(scope,kelios_project::VideoFilterScope::Clip {..}){"clip"}else{"video track"}),
        EditOperation::ResetScopedVideoAdjustments {scope} => format!("Reset {} adjustments",if matches!(scope,kelios_project::VideoFilterScope::Clip {..}){"clip"}else{"video track"}),
        EditOperation::SetOutputCanvas { .. } | EditOperation::PatchOutputCanvas { .. } | EditOperation::SetCanvasAmbient { .. } => String::from("Changed output canvas"),
        EditOperation::SetClipSpeed { speed_milli, .. } => {
            format!("Changed clip speed to {:.2}×", f64::from(*speed_milli) / 1_000.0)
        }
        EditOperation::SetTrackSpeed { speed_milli, .. } => {
            format!("Changed video track speed to {:.2}×", f64::from(*speed_milli) / 1_000.0)
        }
        EditOperation::DeleteTranscriptWords { word_ids, .. } => {
            if word_ids.len() == 1 {
                String::from("Removed transcript word and media")
            } else {
                String::from("Removed transcript sentence and media")
            }
        }
    }
}

#[tauri::command]
async fn apply_editor_edit(
    operation: EditOperation,
    expected_output_path: Option<String>,
    expected_revision: Option<EditorRevision>,
    expected_session_id: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<EditorEditResult> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let label = editor_edit_label(&operation);
        commit_editor_operation_batch(&[operation], expected_output_path.as_deref(),
            expected_revision.as_ref(), expected_session_id.as_deref(), label, &app, &state)
    }).await {
        Ok(result) => result,
        Err(_) => OpResult::err("editor edit failed; reopen the project before retrying"),
    }
}

/// Internal shared commit path. Not a model-callable command: proposal approval,
/// durable receipts and generated-asset journals must precede AI exposure.
fn commit_editor_operation_batch(
    operations: &[EditOperation],
    expected_output_path: Option<&str>,
    expected_revision: Option<&EditorRevision>,
    expected_session_id: Option<&str>,
    label: String,
    app: &tauri::AppHandle,
    state: &State<AppState>,
) -> OpResult<EditorEditResult> {
    let needs_pro = operations.iter().any(|operation| licensing::policy::required_editor_feature(operation).is_some());
    let access = if needs_pro { tauri::async_runtime::block_on(native_feature_access(app)) } else { Default::default() };
    for operation in operations {
        let required = licensing::policy::required_editor_feature(operation);
        if let Some(feature) = required { if let Err(e) = access.require(feature) { return OpResult::err(e); } }
    }
    let _mutation = state.20.lock().unwrap();
    if operations.is_empty() || operations.len() > 100 {
        return OpResult::err("an editor batch must contain between 1 and 100 operations");
    }
    // Serialize the read-modify-write transaction before reading the project.
    // Canvas saves can run alongside unrelated editor controls.
    let mut history = state.12.lock().unwrap();
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    if expected_session_id.is_some_and(|id| id != current.edit_revision.session_id) {
        return OpResult::err("the editor session changed before the edit was applied");
    }
    if let Some(expected) = expected_revision {
        if let Err(error) = expected.require_current(&current.edit_revision) {
            return OpResult::err(error);
        }
    }
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    if expected_output_path.is_some_and(|expected| expected != current.output_path)
    {
        return OpResult::err("the editor project changed before the edit was applied");
    }
    history.ensure_project(&current.output_path);
    let original = current.project;
    let mut edited = original.clone();
    if let Err(error) = edited.apply_edits(operations) {
        return OpResult::err(error.to_string());
    }
    if edited == original {
        return OpResult::ok(EditorEditResult {
            project: original,
            can_undo: !history.undo.is_empty(),
            can_redo: !history.redo.is_empty(),
        });
    }
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_candidate(&original, &edited, &mut history, label,
        |candidate| persist_editor_project(app, &output_path, candidate)) {
        return OpResult::err(error);
    }
    *state.10.lock().unwrap() = Some(make_revised_editor_session(&app, output_path, edited.clone(), revision));
    OpResult::ok(EditorEditResult {
        project: edited,
        can_undo: true,
        can_redo: false,
    })
}

#[tauri::command]
async fn get_editor_history_state(app: tauri::AppHandle) -> EditorHistoryState {
    tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        editor_history_snapshot(state)
    }).await.unwrap_or(EditorHistoryState { can_undo: false, can_redo: false, undo: Vec::new(), redo: Vec::new() })
}

fn editor_history_snapshot(state: State<AppState>) -> EditorHistoryState {
    let _mutation = state.20.lock().unwrap();
    let Some(session) = state.10.lock().unwrap().clone() else {
        return EditorHistoryState {
            can_undo: false,
            can_redo: false,
            undo: Vec::new(),
            redo: Vec::new(),
        };
    };
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&session.output_path);
    EditorHistoryState::from(&*history)
}

fn restore_editor_history(
    undo: bool,
    app: &tauri::AppHandle,
    state: &State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let mut history = state.12.lock().unwrap();
    history.ensure_project(&current.output_path);
    let target = if undo {
        history.undo.pop()
    } else {
        history.redo.pop()
    };
    let Some(target) = target else {
        return OpResult::err(if undo {
            "there is nothing to undo"
        } else {
            "there is nothing to redo"
        });
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(app, &output_path, &target.project) {
        if undo {
            history.undo.push(target);
        } else {
            history.redo.push(target);
        }
        return OpResult::err(error);
    }
    let label = target.label.clone();
    if undo {
        history.push_redo(EditorHistoryEntry {
            project: current.project,
            label,
        });
    } else {
        history.push_undo(EditorHistoryEntry {
            project: current.project,
            label,
        });
    }
    let result = EditorEditResult {
        project: target.project.clone(),
        can_undo: !history.undo.is_empty(),
        can_redo: !history.redo.is_empty(),
    };
    *state.10.lock().unwrap() = Some(make_revised_editor_session(app, output_path, target.project, revision));
    OpResult::ok(result)
}

#[tauri::command]
async fn undo_editor_edit(app: tauri::AppHandle) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, true, None).await
}

#[tauri::command]
async fn redo_editor_edit(app: tauri::AppHandle) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, false, None).await
}

async fn editor_restore_history_task(app: tauri::AppHandle, undo: bool, steps: Option<usize>) -> OpResult<EditorEditResult> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        if let Some(steps) = steps { restore_editor_history_steps_blocking(undo, steps, app.clone(), state) }
        else { restore_editor_history(undo, &app, &state) }
    }).await {
        Ok(result) => result,
        Err(_) => OpResult::err("history restoration failed; reopen the project before retrying"),
    }
}

#[tauri::command]
async fn restore_editor_history_steps(undo: bool, steps: usize, app: tauri::AppHandle) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, undo, Some(steps)).await
}

fn restore_editor_history_steps_blocking(
    undo: bool,
    steps: usize,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    let _mutation = state.20.lock().unwrap();
    restore_editor_history_steps_locked(undo,steps,app,&state)
}
fn restore_editor_history_steps_locked(undo:bool,steps:usize,app:tauri::AppHandle,state:&AppState)->OpResult<EditorEditResult> {
    if steps == 0 || steps > MAX_EDITOR_HISTORY {
        return OpResult::err("invalid history restore point");
    }
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    let revision = match current.edit_revision.next() {
        Ok(revision) => revision,
        Err(error) => return OpResult::err(error),
    };
    let mut history_guard = state.12.lock().unwrap();
    history_guard.ensure_project(&current.output_path);
    let mut candidate = history_guard.clone();
    let Some(project) = candidate.restore_steps(current.project, undo, steps) else {
        return OpResult::err("the selected history point is no longer available");
    };
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(&app, &output_path, &project) {
        return OpResult::err(error);
    }
    let result = EditorEditResult {
        project: project.clone(),
        can_undo: !candidate.undo.is_empty(),
        can_redo: !candidate.redo.is_empty(),
    };
    *history_guard = candidate;
    *state.10.lock().unwrap() = Some(make_revised_editor_session(&app, output_path, project, revision));
    OpResult::ok(result)
}
