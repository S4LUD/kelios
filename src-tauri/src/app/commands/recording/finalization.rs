use super::*;

pub(super) async fn stop_recording(app: tauri::AppHandle) -> OpResult<DoneInfo> {
    if RECORDING_START_IN_PROGRESS.load(Ordering::Acquire) {
        return OpResult::err("Recording is still starting. Please wait for startup to finish.");
    }
    let state = app.state::<AppState>();
    *state.16.lock().unwrap() = None;
    hide_recording_preview(&app);
    hide_annotation_overlay(&app, &state);
    if let Some(overlay) = app.get_webview_window("area-selection-overlay") {
        let _ = overlay.set_ignore_cursor_events(false);
        let _ = overlay.hide();
    }
    let handle = state.0.lock().unwrap().take();
    *RECORDING_FEATURE_AUTHORITY.lock().unwrap() = None;
    let _storage = handle.as_ref().and_then(|_| finish_recording_storage());
    let result = match handle {
        Some(handle) => match tauri::async_runtime::spawn_blocking(move || handle.stop()).await {
            Ok(Ok(output)) => OpResult::ok(DoneInfo {
                audio_processing_warning: output.audio_processing_warning,
                output_path: output.output_path.to_string_lossy().into_owned(),
                format: output.format.to_string(),
                frames_written: output.frames_written,
                backend: output.backend.to_string(),
                fps: output.fps,
                duration_s: output.duration_s,
                audio: output.has_audio,
                separate_media: output.separate_media,
                track_count: output.track_count,
                project: output.project,
            }),
            Ok(Err(err)) => OpResult::err(format!("recording failed: {err:#}")),
            Err(err) => OpResult::err(format!("recording finalization failed: {err}")),
        },
        None => OpResult::err("not recording"),
    };
    set_bubble_controls_visible(&app, &state, true);
    let _ = state.2.lock().unwrap().resume();
    let _ = state.11.lock().unwrap().resume();
    if let Some(controls) = app.get_webview_window("recording-controls") {
        let _ = controls.hide();
    }
    for label in [
        "camera-controls-menu",
        "microphone-controls-menu",
        "recording-delete-confirmation",
    ] {
        if let Some(menu) = app.get_webview_window(label) {
            let _ = menu.hide();
        }
    }
    restore_main_after_recording(&app);
    if let Some(info) = result.data.as_ref() {
        let _mutation = state.20.lock().unwrap();
        if !info.separate_media {
            if let Err(error) = write_combined_project_cache(
                &app,
                std::path::Path::new(&info.output_path),
                &info.project,
            ) {
                eprintln!("could not persist combined editor project: {error}");
            }
        }
        *state.9.lock().unwrap() = Some(info.clone());
        let preserve_editor = cfg!(debug_assertions)
            && state.18.lock().unwrap().editor_active
            && state.10.lock().unwrap().is_some();
        if !preserve_editor {
            let editor_session = make_editor_session(
                &app,
                std::path::PathBuf::from(&info.output_path),
                info.project.clone(),
            );
            state.12.lock().unwrap().reset(&editor_session.output_path);
            *state.10.lock().unwrap() = Some(editor_session);
        }
        notify_recording_complete(&app, &state, info);
    }
    result
}

pub(super) fn remove_discarded_recording(
    app: &tauri::AppHandle,
    output_path: &std::path::Path,
) -> Result<(), String> {
    let recordings_root = default_out_dir(app)
        .canonicalize()
        .map_err(|error| format!("could not resolve recordings folder: {error}"))?;
    let output = output_path
        .canonicalize()
        .map_err(|error| format!("could not resolve discarded recording: {error}"))?;
    if output == recordings_root || !output.starts_with(&recordings_root) {
        return Err(format!(
            "refusing to delete recording outside {}",
            recordings_root.display()
        ));
    }
    let metadata = output
        .metadata()
        .map_err(|error| format!("could not inspect discarded recording: {error}"))?;
    if metadata.is_dir() {
        std::fs::remove_dir_all(&output)
            .map_err(|error| format!("could not delete discarded recording: {error}"))
    } else if metadata.is_file() {
        std::fs::remove_file(&output)
            .map_err(|error| format!("could not delete discarded recording: {error}"))?;
        remove_combined_audio_companions(&output, &recordings_root)
    } else {
        Err("discarded recording is not a regular file or folder".to_string())
    }
}
