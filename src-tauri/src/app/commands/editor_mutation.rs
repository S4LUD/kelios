#[tauri::command]
fn get_editor_session(state: State<AppState>) -> Option<EditorSession> {
    state.10.lock().unwrap().clone()
}

#[tauri::command]
async fn delete_editor_recording(
    path: String,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<OpResult<()>, String> {
    if state.0.lock().unwrap().is_some() {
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
    let is_project = selected.is_dir() && read_editor_project(&selected).is_ok();
    let is_recording = selected.is_file()
        && selected
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| {
                matches!(extension.to_ascii_lowercase().as_str(), "mp4" | "mkv")
            });
    if !is_project && !is_recording {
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
    match tauri::async_runtime::spawn_blocking(move || {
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
    })
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Ok(OpResult::err(format!(
                "could not delete recording: {error}"
            )))
        }
        Err(error) => {
            return Ok(OpResult::err(format!(
                "recording deletion task failed: {error}"
            )))
        }
    }

    // These are reproducible application caches, not user media.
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
fn rename_editor_project(
    name: String,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorSession> {
    let name = match validated_editor_name(&name) {
        Ok(name) => name,
        Err(error) => return OpResult::err(error),
    };
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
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
        let session = make_editor_session(&app, source, project);
        state.12.lock().unwrap().reset(&session.output_path);
        *state.10.lock().unwrap() = Some(session.clone());
        return OpResult::ok(session);
    }
    if destination.exists() {
        return OpResult::err("another recording or project already uses that name");
    }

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

    let session = make_editor_session(&app, destination, project);
    state.12.lock().unwrap().reset(&session.output_path);
    *state.10.lock().unwrap() = Some(session.clone());
    OpResult::ok(session)
}

fn write_editor_project_manifest(
    project_root: &std::path::Path,
    project: &ProjectManifest,
) -> Result<(), String> {
    let manifest_path = project_root.join("project.json");
    let bytes = serde_json::to_vec_pretty(project)
        .map_err(|error| format!("could not encode editor project: {error}"))?;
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
        EditOperation::TrimStart { .. } => String::from("Trimmed clip start"),
        EditOperation::TrimEnd { .. } => String::from("Trimmed clip end"),
        EditOperation::Split { .. } => String::from("Split clip"),
        EditOperation::Move { .. } => String::from("Moved clip"),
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
        EditOperation::SetVideoAdjustment { property, .. } => format!("Changed video {property:?}"),
        EditOperation::ResetVideoAdjustments => String::from("Reset video adjustments"),
        EditOperation::SetOutputCanvas { .. } | EditOperation::PatchOutputCanvas { .. } => String::from("Changed output canvas"),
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
fn apply_editor_edit(
    operation: EditOperation,
    expected_output_path: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    if matches!(&operation, EditOperation::SetTransition { .. }) {
        return OpResult::err("clip transitions are currently unavailable");
    }
    // Serialize the read-modify-write transaction before reading the project.
    // Canvas saves can run alongside unrelated editor controls.
    let mut history = state.12.lock().unwrap();
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
    };
    if expected_output_path
        .as_deref()
        .is_some_and(|expected| expected != current.output_path)
    {
        return OpResult::err("the editor project changed before the edit was applied");
    }
    history.ensure_project(&current.output_path);
    let label = editor_edit_label(&operation);
    let original = current.project;
    let mut edited = original.clone();
    if let Err(error) = edited.apply_edit(operation) {
        return OpResult::err(error.to_string());
    }
    let output_path = std::path::PathBuf::from(&current.output_path);
    if let Err(error) = persist_editor_project(&app, &output_path, &edited) {
        return OpResult::err(error);
    }
    history.push_undo(EditorHistoryEntry {
        project: original,
        label,
    });
    history.redo.clear();
    *state.10.lock().unwrap() = Some(make_editor_session(&app, output_path, edited.clone()));
    OpResult::ok(EditorEditResult {
        project: edited,
        can_undo: true,
        can_redo: false,
    })
}

#[tauri::command]
fn get_editor_history_state(state: State<AppState>) -> EditorHistoryState {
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
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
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
    *state.10.lock().unwrap() = Some(make_editor_session(app, output_path, target.project));
    OpResult::ok(result)
}

#[tauri::command]
fn undo_editor_edit(app: tauri::AppHandle, state: State<AppState>) -> OpResult<EditorEditResult> {
    restore_editor_history(true, &app, &state)
}

#[tauri::command]
fn redo_editor_edit(app: tauri::AppHandle, state: State<AppState>) -> OpResult<EditorEditResult> {
    restore_editor_history(false, &app, &state)
}

#[tauri::command]
fn restore_editor_history_steps(
    undo: bool,
    steps: usize,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<EditorEditResult> {
    if steps == 0 || steps > MAX_EDITOR_HISTORY {
        return OpResult::err("invalid history restore point");
    }
    let current = match state.10.lock().unwrap().clone() {
        Some(session) => session,
        None => return OpResult::err("no editor project is open"),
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
    *state.10.lock().unwrap() = Some(make_editor_session(&app, output_path, project));
    OpResult::ok(result)
}
