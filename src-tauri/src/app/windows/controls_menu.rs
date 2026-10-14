fn recording_controls_menu_state() -> &'static Mutex<Option<String>> {
    static STATE: std::sync::OnceLock<Mutex<Option<String>>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(None))
}

fn recording_controls_menu_generation() -> &'static AtomicU64 {
    static GENERATION: AtomicU64 = AtomicU64::new(0);
    &GENERATION
}

fn close_recording_controls_menu(app: &tauri::AppHandle, expected: Option<&str>) {
    let mut active = recording_controls_menu_state().lock().unwrap();
    if expected.is_some_and(|label| active.as_deref() != Some(label)) {
        return;
    }
    for label in ["camera-controls-menu", "microphone-controls-menu"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
    *active = None;
    recording_controls_menu_generation().fetch_add(1, Ordering::AcqRel);
    drop(active);
    if let Some(controls) = app.get_webview_window("recording-controls") {
        let _ = controls.eval(
            "window.dispatchEvent(new Event('kelios-controls-menu-closed'))",
        );
    }
}

#[cfg(target_os = "windows")]
fn watch_recording_controls_outside_click(
    app: tauri::AppHandle,
    label: String,
    generation: u64,
) {
    use windows::Win32::{
        Foundation::POINT,
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON},
            WindowsAndMessaging::GetCursorPos,
        },
    };

    let pressed = || unsafe {
        GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_MBUTTON.0 as i32) < 0
    };
    while pressed() {
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    loop {
        if recording_controls_menu_generation().load(Ordering::Acquire) != generation {
            return;
        }
        if !pressed() {
            std::thread::sleep(std::time::Duration::from_millis(8));
            continue;
        }
        let Some(menu) = app.get_webview_window(&label) else {
            return;
        };
        let (Ok(position), Ok(size)) = (menu.outer_position(), menu.outer_size()) else {
            close_recording_controls_menu(&app, Some(&label));
            return;
        };
        let mut cursor = POINT::default();
        if unsafe { GetCursorPos(&mut cursor) }.is_err() {
            close_recording_controls_menu(&app, Some(&label));
            return;
        }
        // Toolbar clicks are dispatched by its own buttons. Closing here on
        // mouse-down races the chevron's mouse-up toggle and reopens the menu.
        let toolbar = app.get_webview_window("recording-controls").and_then(|window| {
            Some((window.outer_position().ok()?, window.outer_size().ok()?))
        });
        let inside = point_inside_controls_surface(cursor.x, cursor.y, position.x, position.y, size.width, size.height)
            || toolbar.is_some_and(|(position, size)| {
                point_inside_controls_surface(cursor.x, cursor.y, position.x, position.y, size.width, size.height)
            });
        if !inside {
            close_recording_controls_menu(&app, Some(&label));
            return;
        }
        while pressed() {
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
}

fn point_inside_controls_surface(x: i32, y: i32, left: i32, top: i32, width: u32, height: u32) -> bool {
    let (x, y, left, top) = (i64::from(x), i64::from(y), i64::from(left), i64::from(top));
    x >= left && y >= top && x < left + i64::from(width) && y < top + i64::from(height)
}

#[cfg(test)]
mod controls_menu_click_tests {
    use super::point_inside_controls_surface;

    #[test]
    fn toolbar_and_popup_clicks_are_inside_but_desktop_clicks_are_outside() {
        let inside = |x, y| point_inside_controls_surface(x, y, 100, 100, 216, 200)
            || point_inside_controls_surface(x, y, 80, 306, 340, 50);
        assert!(inside(120, 320), "Chevron press belongs to toolbar, not outside dismissal");
        assert!(inside(120, 150));
        assert!(!inside(120, 303));
        assert!(!inside(500, 320));
        assert!(!inside(420, 320));
        assert!(point_inside_controls_surface(-900, -100, -1000, -200, 216, 200));
        assert!(point_inside_controls_surface(i32::MAX, 0, i32::MAX - 1, 0, 216, 200));
    }
}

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
    *recording_controls_menu_state().lock().unwrap() = None;
    recording_controls_menu_generation().fetch_add(1, Ordering::AcqRel);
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
        Ok(()) => {
            *recording_controls_menu_state().lock().unwrap() = Some(label.to_owned());
            #[cfg(target_os = "windows")]
            {
                let generation =
                    recording_controls_menu_generation().fetch_add(1, Ordering::AcqRel) + 1;
                let watcher_app = app.clone();
                let watcher_label = label.to_owned();
                if let Err(error) = std::thread::Builder::new()
                    .name(String::from("kelios-controls-menu-dismiss"))
                    .spawn(move || {
                        watch_recording_controls_outside_click(
                            watcher_app,
                            watcher_label,
                            generation,
                        )
                    })
                {
                    close_recording_controls_menu(&app, Some(label));
                    return OpResult::err(format!("could not monitor recording controls menu: {error}"));
                }
            }
            OpResult::ok(())
        }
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
    if let Err(error) = window.set_size(tauri::LogicalSize::new(216.0, height)) {
        return OpResult::err(format!("could not resize recording controls menu: {error}"));
    }
    if window.is_visible().unwrap_or(false) {
        if let Some(controls) = window.app_handle().get_webview_window("recording-controls") {
            if let (Some(position), Ok(parent), Ok(parent_size), Ok(size)) =
                (old_position, controls.outer_position(), controls.outer_size(), window.outer_size()) {
                let gap = (6.0 * controls.scale_factor().unwrap_or(1.0).max(0.5)).round() as i32;
                let area = floating_work_area(&controls).unwrap_or((i32::MIN,i32::MIN,0,0));
                let _ = window.set_position(attached_popup_position(
                    position.x,parent,parent_size,size,gap,area));
            }
        }
    }
    keep_recording_toolbar_visible(&window);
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
    let x = (i64::from(position.x) + i64::from(anchor) - i64::from(menu_size.width) / 2)
        .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    // If monitor lookup fails, leave the preferred position unconstrained,
    // rather than moving a popup into a made-up primary-screen rectangle.
    let area = floating_work_area(controls).unwrap_or((i32::MIN,i32::MIN,0,0));
    let _ = menu.set_position(attached_popup_position(x,position,controls_size,menu_size,gap,area));
}
