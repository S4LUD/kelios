fn show_annotation_overlay(
    app: &tauri::AppHandle,
    state: &State<AppState>,
    bounds: (i32, i32, u32, u32),
) {
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return;
    };
    state.13.store(false, Ordering::Release);
    let _ = window.set_position(tauri::PhysicalPosition::new(bounds.0, bounds.1));
    let _ = window.set_size(tauri::PhysicalSize::new(bounds.2.max(1), bounds.3.max(1)));
    configure_floating_window(&window);
    if !set_window_capture_excluded(&window, true) {
        eprintln!("annotation overlay unavailable because capture exclusion failed");
        return;
    }
    let _ = window.set_ignore_cursor_events(true);
    // Avoid keeping a monitor-sized transparent WebView in the compositor
    // until the presenter actually opens the drawing tools.
    let _ = window.hide();
}

fn hide_annotation_overlay(app: &tauri::AppHandle, state: &State<AppState>) {
    state.13.store(false, Ordering::Release);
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
    if active {
        let _ = window.show();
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
