#[tauri::command]
fn start_recording_controls_drag(app: tauri::AppHandle) -> OpResult<()> {
    let Some(window) = app.get_webview_window("recording-controls") else {
        return OpResult::err("recording controls unavailable");
    };
    match window.start_dragging() {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not move recording controls: {err}")),
    }
}

#[tauri::command]
fn show_countdown_overlay(
    value: u64,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let bounds = app
        .get_webview_window("main")
        .and_then(|window| window.current_monitor().ok().flatten())
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            (position.x, position.y, size.width, size.height)
        })
        .unwrap_or_else(|| monitor_bounds_near(0, 0));
    state.7.store(value, Ordering::Release);
    if value == 3 {
        state.8.store(false, Ordering::Release);
    }
    let Some(window) = app.get_webview_window("countdown-overlay") else {
        return OpResult::err("countdown overlay unavailable");
    };
    let _ = window.set_position(tauri::PhysicalPosition::new(bounds.0, bounds.1));
    let _ = window.set_size(tauri::PhysicalSize::new(bounds.2, bounds.3));
    configure_countdown_overlay(&window);
    set_window_capture_excluded(&window, true);
    let _ = window.show();
    let _ = window.set_focus();
    OpResult::ok(())
}

#[tauri::command]
fn hide_countdown_overlay(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.7.store(0, Ordering::Release);
    if let Some(window) = app.get_webview_window("countdown-overlay") {
        let _ = window.hide();
    }
    OpResult::ok(())
}

#[tauri::command]
fn skip_countdown(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.8.store(true, Ordering::Release);
    hide_countdown_overlay(app, state)
}

#[tauri::command]
fn get_countdown_state(state: State<AppState>) -> CountdownState {
    CountdownState {
        value: state.7.load(Ordering::Acquire),
        skipped: state.8.load(Ordering::Acquire),
    }
}

#[tauri::command]
fn pause_recording(state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    match guard.as_mut() {
        Some(handle) => {
            handle.pause();
            OpResult::ok(())
        }
        None => OpResult::err("not recording"),
    }
}

#[tauri::command]
fn resume_recording(state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    match guard.as_mut() {
        Some(handle) => {
            handle.resume();
            OpResult::ok(())
        }
        None => OpResult::err("not recording"),
    }
}

#[tauri::command]
fn set_recording_microphone_muted(muted: bool, state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    match guard.as_mut() {
        Some(handle) => {
            if handle.set_microphone_muted(muted) {
                OpResult::ok(())
            } else {
                OpResult::err("microphone is not enabled for this recording")
            }
        }
        None => OpResult::err("not recording"),
    }
}

#[tauri::command]
fn open_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    let requested_path = std::path::PathBuf::from(path);
    let media_path = if requested_path.is_dir() {
        let (project_root, manifest) = match read_editor_project(&requested_path) {
            Ok(project) => project,
            Err(error) => return OpResult::err(error),
        };
        let Some(screen_track) = manifest
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
        else {
            return OpResult::err("project has no screen recording track");
        };
        let Some(screen_clip) = screen_track.clips.first() else {
            return OpResult::err("project screen track is empty");
        };
        let Some(screen_asset) = manifest
            .assets
            .iter()
            .find(|asset| asset.id == screen_clip.asset_id)
        else {
            return OpResult::err("project screen recording asset is missing");
        };
        project_root.join(&screen_asset.relative_path)
    } else {
        requested_path
    };
    match app
        .opener()
        .open_path(media_path.to_string_lossy().into_owned(), None::<&str>)
    {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not open file: {err}")),
    }
}

#[tauri::command]
fn reveal_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    match app.opener().reveal_item_in_dir(path) {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not open folder: {err}")),
    }
}

/// Starts/stops the persistent settings meter, replacing its worker only when
/// the selected endpoint changes. During recording the desired configuration
/// is retained but the separate preview stream remains paused.
#[tauri::command]
async fn configure_mic_meter(
    enabled: bool,
    device: Option<String>,
    gain: Option<f32>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    let state: State<AppState> = app.state();
    let recording = state.0.lock().unwrap().is_some();
    let device = device.filter(|value| !value.is_empty());
    let configured =
        state
            .2
            .lock()
            .unwrap()
            .configure(enabled, device, normalized_audio_gain(gain), !recording);
    match configured {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(err),
    }
}

/// Lock-free cached read; never opens a device or waits for audio packets.
#[tauri::command]
fn get_mic_level(state: State<AppState>) -> f32 {
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        if handle.microphone_muted() {
            return 0.0;
        }
        let gain = state.2.lock().unwrap().gain;
        (kelios_engine::load_audio_level(&handle.mic_level) * gain).clamp(0.0, 1.0)
    } else {
        state.2.lock().unwrap().level()
    }
}

#[tauri::command]
async fn configure_system_meter(
    enabled: bool,
    device: Option<String>,
    gain: Option<f32>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    let state: State<AppState> = app.state();
    let recording = state.0.lock().unwrap().is_some();
    let device = device.filter(|value| !value.is_empty());
    let configured = state.11.lock().unwrap().configure(
        enabled,
        device,
        normalized_audio_gain(gain),
        !recording,
    );
    match configured {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(error),
    }
}

/// Lock-free cached read from either the active recording or idle loopback
/// meter. This never opens a device on the UI thread.
#[tauri::command]
fn get_system_level(state: State<AppState>) -> f32 {
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        let gain = state.11.lock().unwrap().gain;
        (kelios_engine::load_audio_level(&handle.system_level) * gain).clamp(0.0, 1.0)
    } else {
        state.11.lock().unwrap().level()
    }
}
