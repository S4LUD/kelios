use super::*;

pub(super) fn set_recording_camera_enabled_blocking(
    enabled: bool,
    app: tauri::AppHandle,
) -> OpResult<()> {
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
                let _ = show_system_notification(&app, "Camera unavailable", "No camera detected.");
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
}

pub(super) fn set_recording_camera_device_blocking(
    device: Option<String>,
    app: tauri::AppHandle,
    generation: u64,
) -> OpResult<()> {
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
}

pub(super) fn persist_runtime_camera_selection(
    app: &tauri::AppHandle,
    state: &State<AppState>,
    device: Option<String>,
) -> Result<(), String> {
    let mut preferences = state.15.lock().unwrap();
    preferences.camera_device = device.unwrap_or_default();
    write_preferences(app, &preferences)
}

pub(super) fn runtime_camera_config(
    app: &tauri::AppHandle,
    state: &State<AppState>,
) -> Option<kelios_engine::ExternalCameraConfig> {
    let slot = state.1.lock().unwrap().as_ref()?.slot.clone();
    let target = state
        .16
        .lock()
        .unwrap()
        .unwrap_or_else(|| monitor_bounds_near(0, 0));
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
