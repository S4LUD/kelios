#[tauri::command]
fn set_recording_controls_menu(
    menu: Option<String>,
    anchor_x: Option<f64>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    let Some(controls) = app.get_webview_window("recording-controls") else {
        return OpResult::err("recording controls unavailable");
    };
    for label in [
        "camera-controls-menu",
        "microphone-controls-menu",
        "recording-delete-confirmation",
    ] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
    let Some(menu) = menu else {
        return OpResult::ok(());
    };
    let label = match menu.as_str() {
        "camera" => "camera-controls-menu",
        "microphone" => "microphone-controls-menu",
        _ => return OpResult::err("unknown recording controls menu"),
    };
    let Some(menu_window) = app.get_webview_window(label) else {
        return OpResult::err("recording controls menu unavailable");
    };
    position_controls_menu(&controls, &menu_window, anchor_x);
    configure_floating_window(&menu_window);
    require_window_capture_excluded(&menu_window);
    match menu_window.show() {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(format!("could not show recording controls menu: {error}")),
    }
}

#[tauri::command]
fn resize_recording_controls_menu(
    height: f64,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    let maximum = match window.label() {
        "camera-controls-menu" => 320.0,
        "microphone-controls-menu" => 210.0,
        _ => return OpResult::err("invalid recording controls menu"),
    };
    let height = height.clamp(32.0, maximum);
    let old_position = window.outer_position().ok();
    let old_height = window.outer_size().ok().map(|size| size.height as i32);
    if let Err(error) = window.set_size(tauri::LogicalSize::new(216.0, height)) {
        return OpResult::err(format!("could not resize recording controls menu: {error}"));
    }
    if window.is_visible().unwrap_or(false) {
        if let (Some(position), Some(old_height), Ok(size)) =
            (old_position, old_height, window.outer_size())
        {
            let y = position.y + old_height - size.height as i32;
            let _ = window.set_position(tauri::PhysicalPosition::new(position.x, y));
        }
    }
    OpResult::ok(())
}

fn position_controls_menu(
    controls: &tauri::WebviewWindow,
    menu: &tauri::WebviewWindow,
    anchor_x: Option<f64>,
) {
    let (Ok(position), Ok(controls_size), Ok(menu_size)) = (
        controls.outer_position(),
        controls.outer_size(),
        menu.outer_size(),
    ) else {
        return;
    };
    let gap = (6.0 * controls.scale_factor().unwrap_or(1.0).max(0.5)).round() as i32;
    let scale = controls.scale_factor().unwrap_or(1.0).max(0.5);
    let anchor = anchor_x
        .filter(|value| value.is_finite())
        .map(|value| (value * scale).round() as i32)
        .unwrap_or(controls_size.width as i32 / 2);
    let mut x = position.x + anchor - menu_size.width as i32 / 2;
    if let Ok(Some(monitor)) = controls.current_monitor() {
        let left = monitor.position().x;
        let right = left + monitor.size().width as i32 - menu_size.width as i32;
        x = x.clamp(left, right.max(left));
    }
    let y = position.y - menu_size.height as i32 - gap;
    let _ = menu.set_position(tauri::PhysicalPosition::new(x, y));
}
