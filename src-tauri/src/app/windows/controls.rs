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
fn set_recording_delete_confirmation(
    open: bool,
    app: tauri::AppHandle,
) -> OpResult<()> {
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
    let x = (i64::from(position.x) + i64::from(controls_size.width) - i64::from(confirmation_size.width))
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    let area = floating_work_area(&controls).unwrap_or((i32::MIN,i32::MIN,0,0));
    let _ = confirmation.set_position(attached_popup_position(x,position,controls_size,confirmation_size,gap,area));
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
async fn set_recording_microphone_enabled(
    enabled: bool,
    app: tauri::AppHandle,
) -> OpResult<()> {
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
fn set_recording_microphone_muted(
    muted: bool,
    state: State<AppState>,
) -> OpResult<()> {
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
async fn set_recording_camera_enabled(
    enabled: bool,
    app: tauri::AppHandle,
) -> OpResult<()> {
    if enabled {
        let access = recording_feature_access(&app).await;
        let state = app.state::<AppState>();
        if state.3.lock().unwrap().shape != CameraShape::Circle || !matches!(&state.6.read().unwrap().background, kelios_cam::BackgroundEffect::None) {
            if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) { return OpResult::err(e); }
        }
    }
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        if !enabled {
            let mut guard = state.0.lock().unwrap();
            let Some(handle) = guard.as_mut() else {
                return OpResult::err("not recording");
            };
            if !handle.set_camera_enabled(false) {
                return OpResult::err("camera is not active");
            }
            drop(guard);
            hide_bubble(&app);
            return match persist_runtime_camera_selection(&app, &state, None) {
                Ok(()) => OpResult::ok(()),
                Err(error) => OpResult::err(error),
            };
        }

        let already_attached = state
            .0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(EngineHandle::camera_available);
        let preview_available = state.1.lock().unwrap().is_some();
        if !already_attached || !preview_available {
            let requested = state
                .1
                .lock()
                .unwrap()
                .as_ref()
                .map(|preview| preview.device.clone())
                .unwrap_or_else(|| state.15.lock().unwrap().camera_device.clone());
            let generation = state.4.fetch_add(1, Ordering::AcqRel) + 1;
            let _transition = state.5.lock().unwrap();
            let device = match canonical_camera_id(normalized_device(Some(requested))) {
                Ok(device) => device,
                Err(_) => {
                    let _ = show_system_notification(
                        &app,
                        "Camera unavailable",
                        "No camera detected.",
                    );
                    return OpResult::err("No camera detected.");
                }
            };
            let started = start_preview_inner(&state, device, generation);
            if !started.ok {
                let message = started
                    .error
                    .unwrap_or_else(|| String::from("No camera detected."));
                let _ = show_system_notification(&app, "Camera unavailable", &message);
                return OpResult::err(message);
            }
            let Some(window) = app.get_webview_window("cam-bubble") else {
                return OpResult::err("camera preview window is unavailable");
            };
            require_window_capture_excluded(&window);
            let preferences = state.15.lock().unwrap().clone();
            let bubble = state.3.lock().unwrap();
            let (width, height) = bubble_window_dimensions(&bubble);
            drop(bubble);
            show_bubble(&app, &preferences.camera_corner, width, height);
            let config = match runtime_camera_config(&app, &state) {
                Some(config) => config,
                None => return OpResult::err("camera preview could not be attached"),
            };
            let mut guard = state.0.lock().unwrap();
            let Some(handle) = guard.as_mut() else {
                return OpResult::err("recording ended while the camera was starting");
            };
            if handle.camera_available() {
                if !handle.set_external_camera_slot(config.slot) {
                    return OpResult::err("camera preview could not be reattached");
                }
            } else if let Err(error) = handle.attach_external_camera(config) {
                return OpResult::err(format!("could not attach camera: {error:#}"));
            }
        } else {
            let mut guard = state.0.lock().unwrap();
            let Some(handle) = guard.as_mut() else {
                return OpResult::err("not recording");
            };
            handle.set_camera_enabled(true);
            if let Some(window) = app.get_webview_window("cam-bubble") {
                require_window_capture_excluded(&window);
                let _ = window.show();
            }
        }
        let selected = state
            .1
            .lock()
            .unwrap()
            .as_ref()
            .map(|preview| preview.device.clone());
        match selected {
            Some(device) => match persist_runtime_camera_selection(&app, &state, Some(device)) {
                Ok(()) => OpResult::ok(()),
                Err(error) => OpResult::err(error),
            },
            None => OpResult::err("camera preview is unavailable"),
        }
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
    { let state = app.state::<AppState>();
      if state.3.lock().unwrap().shape != CameraShape::Circle || !matches!(&state.6.read().unwrap().background, kelios_cam::BackgroundEffect::None) {
        if let Err(e) = access.require(licensing::policy::Feature::AdvancedCamera) { return OpResult::err(e); }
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
        let state: State<AppState> = app.state();
        let _transition = state.5.lock().unwrap();
        let device = match canonical_camera_id(normalized_device(device)) {
            Ok(device) => device,
            Err(error) => return OpResult::err(error),
        };
        let started = start_preview_inner(&state, device.clone(), generation);
        if !started.ok {
            return started;
        }
        let Some(config) = runtime_camera_config(&app, &state) else {
            return OpResult::err("camera preview could not be attached");
        };
        {
            let mut guard = state.0.lock().unwrap();
            let Some(handle) = guard.as_mut() else {
                return OpResult::err("recording ended while the camera was changing");
            };
            if handle.camera_available() {
                if !handle.set_external_camera_slot(config.slot.clone()) {
                    return OpResult::err("camera source could not be changed");
                }
            } else if let Err(error) = handle.attach_external_camera(config) {
                return OpResult::err(format!("could not attach camera: {error:#}"));
            }
        }
        if let Some(window) = app.get_webview_window("cam-bubble") {
            require_window_capture_excluded(&window);
        }
        let preferences = state.15.lock().unwrap().clone();
        let bubble = state.3.lock().unwrap();
        let (width, height) = bubble_window_dimensions(&bubble);
        drop(bubble);
        show_bubble(&app, &preferences.camera_corner, width, height);
        match persist_runtime_camera_selection(&app, &state, Some(device)) {
            Ok(()) => OpResult::ok(()),
            Err(error) => OpResult::err(error),
        }
    })
    .await
    {
        Ok(result) => result,
        Err(error) => OpResult::err(format!("camera switch worker failed: {error}")),
    }
}

fn persist_runtime_camera_selection(
    app: &tauri::AppHandle,
    state: &State<AppState>,
    device: Option<String>,
) -> Result<(), String> {
    let mut preferences = state.15.lock().unwrap();
    preferences.camera_device = device.unwrap_or_default();
    write_preferences(app, &preferences)
}

fn runtime_camera_config(
    app: &tauri::AppHandle,
    state: &State<AppState>,
) -> Option<kelios_engine::ExternalCameraConfig> {
    let slot = state.1.lock().unwrap().as_ref()?.slot.clone();
    let target = state.16.lock().unwrap().unwrap_or_else(|| monitor_bounds_near(0, 0));
    let bubble = state.3.lock().unwrap();
    let (pip_width, _) = bubble_dimensions(bubble.size_index, bubble.shape);
    let shape = bubble.shape.engine();
    drop(bubble);
    let window = app.get_webview_window("cam-bubble")?;
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let position = window.outer_position().ok()?;
    Some(kelios_engine::ExternalCameraConfig {
        slot,
        pip_width: (pip_width * scale).round().max(64.0) as u32,
        placement: kelios_engine::CameraPlacement::Absolute {
            x: position.x - target.0,
            y: position.y - target.1,
        },
        shape,
    })
}

#[tauri::command]
async fn set_recording_zoom(scale: f32, app: tauri::AppHandle) -> OpResult<()> {
    if scale > 1.0 {
        if let Err(e) = recording_feature_access(&app).await.require(licensing::policy::Feature::SmartZoom) { return OpResult::err(e); }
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
        if let Err(error) = recover_editor_transactions(&app, &requested_path) { return OpResult::err(error); }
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
