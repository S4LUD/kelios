use editor_mutation_history::*;
use editor_mutation_labels::editor_edit_label;
use editor_mutation_project_files::*;

#[tauri::command]
async fn get_editor_session(app: tauri::AppHandle) -> Option<EditorSession> {
    tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _mutation = state.20.lock().unwrap();
        let snapshot = state.10.lock().unwrap().clone();
        if let Some(session) = snapshot.as_ref() {
            cleanup_retired_editor_voices(&app, &state, session);
        }
        snapshot
    })
    .await
    .ok()
    .flatten()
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
    })
    .await
    .map_err(|error| format!("recording deletion task failed: {error}"))?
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
    if let Err(error) = protect_active_recording_path(&selected) {
        return Ok(OpResult::err(error));
    }
    if let Some(task) = state.14.lock().unwrap().as_ref() {
        if task.outcome.lock().unwrap().is_none() {
            match deletion_overlaps_running_export(&selected, &task.source_path, &task.destination)
            {
                Ok(false) => {}
                Ok(true) => {
                    return Ok(OpResult::err(
                        "Wait for the export to finish before deleting its project or output.",
                    ))
                }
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

fn deletion_overlaps_running_export(
    selected: &std::path::Path,
    source: &str,
    destination: &str,
) -> Result<bool, String> {
    let source = normalize_recording_path(std::path::Path::new(source))
        .map_err(|_| "Could not verify the project used by the running export.".to_owned())?;
    let destination = normalize_recording_path(std::path::Path::new(destination))
        .map_err(|_| "Could not verify the output used by the running export.".to_owned())?;
    Ok(storage_paths_overlap(&source, source.is_dir(), selected)
        || storage_paths_overlap(&destination, false, selected))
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

#[tauri::command]
async fn rename_editor_project(name: String, expected_revision:EditorRevision, app: tauri::AppHandle) -> OpResult<EditorSession> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        rename_editor_project_blocking(name, expected_revision, app.clone(), state)
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("project rename failed"),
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
        commit_editor_operation_batch(
            &[operation],
            expected_output_path.as_deref(),
            expected_revision.as_ref(),
            expected_session_id.as_deref(),
            label,
            &app,
            &state,
        )
    })
    .await
    {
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
    let needs_pro = operations
        .iter()
        .any(|operation| licensing::policy::required_editor_feature(operation).is_some());
    let access = if needs_pro {
        tauri::async_runtime::block_on(native_feature_access(app))
    } else {
        Default::default()
    };
    for operation in operations {
        let required = licensing::policy::required_editor_feature(operation);
        if let Some(feature) = required {
            if let Err(e) = access.require(feature) {
                return OpResult::err(e);
            }
        }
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
    if expected_output_path.is_some_and(|expected| expected != current.output_path) {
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
    if let Err(error) =
        persist_editor_candidate(&original, &edited, &mut history, label, |candidate| {
            persist_editor_project(app, &output_path, candidate)
        })
    {
        return OpResult::err(error);
    }
    *state.10.lock().unwrap() = Some(make_revised_editor_session(
        &app,
        output_path,
        edited.clone(),
        revision,
    ));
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
    })
    .await
    .unwrap_or(EditorHistoryState {
        can_undo: false,
        can_redo: false,
        undo: Vec::new(),
        redo: Vec::new(),
    })
}

#[tauri::command]
async fn undo_editor_edit(app: tauri::AppHandle) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, true, None).await
}

#[tauri::command]
async fn redo_editor_edit(app: tauri::AppHandle) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, false, None).await
}

async fn editor_restore_history_task(
    app: tauri::AppHandle,
    undo: bool,
    steps: Option<usize>,
) -> OpResult<EditorEditResult> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        if let Some(steps) = steps {
            restore_editor_history_steps_blocking(undo, steps, app.clone(), state)
        } else {
            restore_editor_history(undo, &app, &state)
        }
    })
    .await
    {
        Ok(result) => result,
        Err(_) => OpResult::err("history restoration failed; reopen the project before retrying"),
    }
}

#[tauri::command]
async fn restore_editor_history_steps(
    undo: bool,
    steps: usize,
    app: tauri::AppHandle,
) -> OpResult<EditorEditResult> {
    editor_restore_history_task(app, undo, Some(steps)).await
}
