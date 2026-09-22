fn show_annotation_overlay(
    app: &tauri::AppHandle,
    state: &State<AppState>,
    host_bounds: (i32, i32, u32, u32),
    canvas_bounds: (i32, i32, u32, u32),
) {
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return;
    };
    state.13.store(false, Ordering::Release);
    let _ = window.set_position(tauri::PhysicalPosition::new(host_bounds.0, host_bounds.1));
    let _ = window.set_size(tauri::PhysicalSize::new(
        host_bounds.2.max(1),
        host_bounds.3.max(1),
    ));
    configure_floating_window(&window);
    if !require_window_capture_excluded(&window) {
        eprintln!("annotation overlay unavailable because capture exclusion failed");
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let canvas_x = f64::from(canvas_bounds.0 - host_bounds.0) / scale;
    let canvas_y = f64::from(canvas_bounds.1 - host_bounds.1) / scale;
    let canvas_width = f64::from(canvas_bounds.2.max(1)) / scale;
    let canvas_height = f64::from(canvas_bounds.3.max(1)) / scale;
    let host_width = f64::from(host_bounds.2.max(1)) / scale;
    let host_height = f64::from(host_bounds.3.max(1)) / scale;
    const TOOLBAR_GAP: f64 = 12.0;
    const TOOLBAR_HEIGHT: f64 = 46.0;
    let toolbar_top = if canvas_y >= TOOLBAR_HEIGHT + TOOLBAR_GAP {
        canvas_y - TOOLBAR_HEIGHT - TOOLBAR_GAP
    } else if host_height - (canvas_y + canvas_height) >= TOOLBAR_HEIGHT + TOOLBAR_GAP {
        canvas_y + canvas_height + TOOLBAR_GAP
    } else {
        18.0
    };
    // Keep the full tool palette visible even when the selected area hugs a
    // display edge. Its vertical position still follows the selected area.
    let toolbar_left = host_width / 2.0;
    let layout_script = format!(
        "document.documentElement.style.setProperty('--annotation-canvas-x','{canvas_x}px');\
         document.documentElement.style.setProperty('--annotation-canvas-y','{canvas_y}px');\
         document.documentElement.style.setProperty('--annotation-canvas-width','{canvas_width}px');\
         document.documentElement.style.setProperty('--annotation-canvas-height','{canvas_height}px');\
         document.documentElement.style.setProperty('--annotation-toolbar-top','{toolbar_top}px');\
         document.documentElement.style.setProperty('--annotation-toolbar-left','{toolbar_left}px');"
    );
    let _ = window.eval(&layout_script);
    let _ = window.set_ignore_cursor_events(true);
    // Avoid keeping a monitor-sized transparent WebView in the compositor
    // until the presenter actually opens the drawing tools.
    let _ = window.hide();
}

fn hide_annotation_overlay(app: &tauri::AppHandle, state: &State<AppState>) {
    state.13.store(false, Ordering::Release);
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(false);
        handle.set_cursor_suppressed(false);
    }
    if let Some(window) = app.get_webview_window("annotation-overlay") {
        let _ = window.set_ignore_cursor_events(true);
        let _ = window.hide();
    }
}

#[tauri::command]
fn toggle_annotation_mode(app: tauri::AppHandle, state: State<AppState>) -> OpResult<bool> {
    if state.0.lock().unwrap().is_none() {
        return OpResult::err("annotations are available only while recording");
    }
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return OpResult::err("annotation overlay is unavailable");
    };
    let active = !state.13.load(Ordering::Acquire);
    if let Err(error) = window.set_ignore_cursor_events(!active) {
        return OpResult::err(format!("could not change annotation input mode: {error}"));
    }
    state.13.store(active, Ordering::Release);
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(active);
    }
    if active {
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.eval("document.getElementById('annotation-root')?.focus()");
    } else if !state
        .0
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(EngineHandle::annotations_visible)
    {
        let _ = window.hide();
    }
    if !active {
        if let Some(handle) = state.0.lock().unwrap().as_ref() {
            handle.set_cursor_suppressed(false);
        }
    }
    OpResult::ok(active)
}

#[tauri::command]
fn close_annotation_mode(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.13.store(false, Ordering::Release);
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(false);
        handle.set_cursor_suppressed(false);
    }
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return OpResult::err("annotation overlay is unavailable");
    };
    match window.set_ignore_cursor_events(true) {
        Ok(()) => {
            if !state
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(EngineHandle::annotations_visible)
            {
                let _ = window.hide();
            }
            OpResult::ok(())
        }
        Err(error) => OpResult::err(format!("could not close annotation mode: {error}")),
    }
}

#[tauri::command]
fn set_annotation_scene(
    scene: kelios_project::AnnotationScene,
    committed: bool,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let empty = scene.strokes.is_empty();
    let guard = state.0.lock().unwrap();
    let Some(handle) = guard.as_ref() else {
        return OpResult::err("not recording");
    };
    match handle.replace_annotations(scene, committed) {
        Ok(()) => {
            drop(guard);
            if empty && !state.13.load(Ordering::Acquire) {
                if let Some(window) = app.get_webview_window("annotation-overlay") {
                    let _ = window.hide();
                }
            }
            OpResult::ok(())
        }
        Err(error) => OpResult::err(format!("invalid annotation scene: {error}")),
    }
}

#[tauri::command]
fn set_recording_cursor_suppressed(
    suppressed: bool,
    state: State<AppState>,
) -> OpResult<()> {
    let guard = state.0.lock().unwrap();
    let Some(handle) = guard.as_ref() else {
        return OpResult::err("not recording");
    };
    handle.set_cursor_suppressed(suppressed);
    OpResult::ok(())
}
