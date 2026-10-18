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
fn set_recording_delete_confirmation(open: bool, app: tauri::AppHandle) -> OpResult<()> {
    let Some(controls) = app.get_webview_window("recording-controls") else {
        return OpResult::err("recording controls unavailable");
    };
    let Some(confirmation) = app.get_webview_window("recording-delete-confirmation") else {
        return OpResult::err("recording deletion confirmation unavailable");
    };
    if !open {
        let _ = confirmation.eval(
            "document.getElementById('recording-delete-confirmation')?.classList.remove('open')",
        );
        let _ = confirmation.set_ignore_cursor_events(true);
        return OpResult::ok(());
    }
    for label in ["camera-controls-menu", "microphone-controls-menu"] {
        if let Some(menu) = app.get_webview_window(label) {
            let _ = menu.hide();
        }
    }
    let (Ok(position), Ok(controls_size), Ok(confirmation_size)) = (
        controls.outer_position(),
        controls.outer_size(),
        confirmation.outer_size(),
    ) else {
        return OpResult::err("could not position recording deletion confirmation");
    };
    let scale = controls.scale_factor().unwrap_or(1.0).max(0.5);
    let gap = (6.0 * scale).round() as i32;
    let x = (i64::from(position.x) + i64::from(controls_size.width)
        - i64::from(confirmation_size.width))
    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let area = floating_work_area(&controls).unwrap_or((i32::MIN, i32::MIN, 0, 0));
    let _ = confirmation.set_position(attached_popup_position(
        x,
        position,
        controls_size,
        confirmation_size,
        gap,
        area,
    ));
    configure_floating_window(&confirmation);
    require_window_capture_excluded(&confirmation);
    if !confirmation.is_visible().unwrap_or(false) {
        let _ = confirmation.eval(
            "document.getElementById('recording-delete-confirmation')?.classList.remove('open')",
        );
        if let Err(error) = confirmation.show() {
            return OpResult::err(format!("could not show deletion confirmation: {error}"));
        }
    }
    let _ = confirmation.set_always_on_top(true);
    let _ = confirmation.set_ignore_cursor_events(false);
    let _ = confirmation.eval(
        "requestAnimationFrame(() => requestAnimationFrame(() => document.getElementById('recording-delete-confirmation')?.classList.add('open')))",
    );
    OpResult::ok(())
}

#[tauri::command]
async fn set_recording_microphone_device(
    device: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let mut guard = state.0.lock().unwrap();
        let Some(handle) = guard.as_mut() else {
            return OpResult::err("not recording");
        };
        match handle.set_microphone_device(device.filter(|value| !value.is_empty())) {
            Ok(true) => OpResult::ok(()),
            Ok(false) => OpResult::err("microphone source is unavailable or already selected"),
            Err(error) => OpResult::err(format!("could not switch microphone: {error:#}")),
        }
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("microphone switch worker failed: {error}")),
    }
}

#[tauri::command]
async fn set_recording_microphone_enabled(enabled: bool, app: tauri::AppHandle) -> OpResult<()> {
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let mut guard = state.0.lock().unwrap();
        let Some(handle) = guard.as_mut() else {
            return OpResult::err("not recording");
        };
        match handle.set_microphone_enabled(enabled) {
            Ok(true) => OpResult::ok(()),
            Ok(false) => OpResult::ok(()),
            Err(error) => OpResult::err(format!("could not change microphone state: {error:#}")),
        }
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("microphone control task failed: {error}")),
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
fn set_recording_smart_zoom_enabled(enabled: bool, state: State<AppState>) -> OpResult<()> {
    let mut guard=state.0.lock().unwrap();
    let Some(handle)=guard.as_mut() else {return OpResult::err("not recording");};
    match handle.set_smart_zoom_enabled(enabled) {
        Ok(())=>OpResult::ok(()),
        Err(error)=>OpResult::err(error.to_string()),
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
fn set_recording_system_audio_muted(muted: bool, state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    let Some(handle) = guard.as_mut() else {
        return OpResult::err("not recording");
    };
    if handle.set_system_audio_muted(muted) {
        OpResult::ok(())
    } else {
        OpResult::err("system audio is not enabled for this recording")
    }
}

#[tauri::command]
async fn set_recording_camera_enabled(enabled: bool, app: tauri::AppHandle) -> OpResult<()> {
    if enabled {
        let access = recording_feature_access(&app).await;
        let state = app.state::<AppState>();
        if state.3.lock().unwrap().shape != CameraShape::Circle
            || !matches!(
                &state.6.read().unwrap().background,
                kelios_cam::BackgroundEffect::None
            )
        {
            if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) {
                return OpResult::err(e);
            }
        }
    }
    match tauri::async_runtime::spawn_blocking(move || {
        recording_control_camera::set_recording_camera_enabled_blocking(enabled, app)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("camera worker failed: {error}")),
    }
}

#[tauri::command]
async fn set_recording_camera_device(
    device: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    let access = recording_feature_access(&app).await;
    {
        let state = app.state::<AppState>();
        if state.3.lock().unwrap().shape != CameraShape::Circle
            || !matches!(
                &state.6.read().unwrap().background,
                kelios_cam::BackgroundEffect::None
            )
        {
            if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) {
                return OpResult::err(e);
            }
        }
    }
    let generation = {
        let state: State<AppState> = app.state();
        if state.0.lock().unwrap().is_none() {
            return OpResult::err("not recording");
        }
        state.4.fetch_add(1, Ordering::AcqRel) + 1
    };
    match tauri::async_runtime::spawn_blocking(move || {
        recording_control_camera::set_recording_camera_device_blocking(device, app, generation)
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("camera switch worker failed: {error}")),
    }
}

#[tauri::command]
async fn set_recording_zoom(scale: f32, app: tauri::AppHandle) -> OpResult<()> {
    if scale > 1.0 {
        if let Err(e) = recording_feature_access(&app)
            .await
            .require(licensing::policy::Feature::SmartZoom)
        {
            return OpResult::err(e);
        }
    }
    let state = app.state::<AppState>();
    let guard = state.0.lock().unwrap();
    match guard.as_ref() {
        Some(handle) if handle.set_zoom(scale) => OpResult::ok(()),
        Some(_) => OpResult::err("unsupported recording zoom level"),
        None => OpResult::err("not recording"),
    }
}

#[tauri::command]
fn set_recording_live_preview(
    enabled: bool,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    {
        let guard = state.0.lock().unwrap();
        let Some(handle) = guard.as_ref() else {
            return OpResult::err("not recording");
        };
        handle.set_live_preview_enabled(enabled);
    }
    if enabled {
        let bounds = state
            .16
            .lock()
            .unwrap()
            .unwrap_or_else(|| monitor_bounds_near(0, 0));
        show_recording_preview(&app, bounds);
    } else {
        hide_recording_preview(&app);
    }
    OpResult::ok(())
}

#[tauri::command]
fn open_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    let state: State<AppState> = app.state();
    let _mutation = state.20.lock().unwrap();
    let requested_path = std::path::PathBuf::from(path);
    let media_path = if requested_path.is_dir() {
        if let Err(error) = recover_editor_transactions(&app, &requested_path) {
            return OpResult::err(error);
        }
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
        if handle.system_audio_muted() {
            return 0.0;
        }
        let gain = state.11.lock().unwrap().gain;
        (kelios_engine::load_audio_level(&handle.system_level) * gain).clamp(0.0, 1.0)
    } else {
        state.11.lock().unwrap().level()
    }
}
