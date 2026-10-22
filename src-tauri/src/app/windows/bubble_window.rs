/// Uses the configured corner on first show or an explicit corner change.
/// Re-showing the preview (including recording startup) preserves its origin.
fn show_bubble(app: &tauri::AppHandle, corner: &str, width: f64, height: f64) {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return;
    };
    let state = app.state::<AppState>();
    let reposition = {
        let bubble = state.3.lock().unwrap();
        bubble.placement_corner.as_deref() != Some(corner)
    };
    if !reposition {
        let _ = win.show();
        return;
    }
    let monitor = app.primary_monitor().ok().flatten();
    let scale = monitor
        .as_ref()
        .map(|monitor| monitor.scale_factor())
        .unwrap_or(1.0)
        .max(0.5);
    #[cfg(target_os = "windows")]
    let (x0, y0, w, h) = work_area();
    #[cfg(not(target_os = "windows"))]
    let (x0, y0, w, h) = monitor
        .as_ref()
        .map(|monitor| {
            let work_area = monitor.work_area();
            (
                work_area.position.x,
                work_area.position.y,
                work_area.size.width,
                work_area.size.height,
            )
        })
        .unwrap_or_else(work_area);
    let width = (width * scale).round();
    let height = (height * scale).round();
    let m = (24.0 * scale).round();
    let (x0, y0, w, h) = (x0 as f64, y0 as f64, w as f64, h as f64);
    let (x, y) = match corner {
        "tl" => (x0 + m, y0 + m),
        "tr" => (x0 + w - width - m, y0 + m),
        "bl" => (x0 + m, y0 + h - height - m),
        _ => (x0 + w - width - m, y0 + h - height - m),
    };
    let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
        width: width as u32,
        height: height as u32,
    }));
    if win.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
        x: x.round() as i32,
        y: y.round() as i32,
    })).is_ok() {
        state.3.lock().unwrap().placement_corner = Some(corner.to_owned());
    }
    let _ = win.show();
}

fn hide_bubble(app: &tauri::AppHandle) {
    let from_bubble = camera_menu_parent().lock().unwrap().as_deref() == Some("cam-bubble");
    if from_bubble { close_recording_controls_menu(app, Some("camera-controls-menu")); }
    if let Some(win) = app.get_webview_window("cam-bubble") {
        let _ = win.hide();
    }
}

fn record_camera_layout_change(
    window: &tauri::WebviewWindow,
    state: &State<AppState>,
    appearance: &BubbleAppearance,
) {
    let Ok(position) = window.outer_position() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let pip_width = (f64::from(appearance.width) * scale).round().max(1.0) as u32;
    if let Some(recording) = state.0.lock().unwrap().as_mut() {
        recording.update_external_camera_layout(
            appearance.shape.engine(),
            pip_width,
            (position.x, position.y),
        );
    }
}

/// Native move events include dragging the bubble's descendants. Process them
/// in order off the UI thread: recording commands may hold the engine mutex
/// while waiting for a native window operation, so locking it here can deadlock.
fn record_camera_bubble_moved(window: &tauri::Window, position: tauri::PhysicalPosition<i32>) {
    type CameraMove = (tauri::AppHandle, tauri::PhysicalPosition<i32>, f64);
    static MOVES: OnceLock<std::sync::mpsc::Sender<CameraMove>> = OnceLock::new();
    let sender = MOVES.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel::<CameraMove>();
        std::thread::spawn(move || {
            while let Ok((app, position, scale)) = receiver.recv() {
                let state: State<AppState> = app.state();
                let appearance = bubble_appearance(&state.3.lock().unwrap());
                let width = (f64::from(appearance.width) * scale).round().max(1.0) as u32;
                let mut recording = state.0.lock().unwrap();
                if let Some(recording) = recording.as_mut() {
                    recording.update_external_camera_layout(
                        appearance.shape.engine(),
                        width,
                        (position.x, position.y),
                    );
                }
            }
        });
        sender
    });
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let _ = sender.send((window.app_handle().clone(), position, scale));
}

/// Applies transparency to both the webview and its native host window.
/// Tauri's static `transparent`/`shadow` flags are sufficient on Windows,
/// while AppKit may otherwise retain an opaque backing surface and recompute
/// a shadow after a borderless window is resized.
fn configure_floating_window(win: &tauri::WebviewWindow) {
    let _ = win.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
    let _ = win.set_shadow(false);

    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindow;

        let Ok(pointer) = win.ns_window() else {
            return;
        };
        if pointer.is_null() {
            return;
        }
        let window = unsafe { &*pointer.cast::<NSWindow>() };
        window.setOpaque(false);
        window.setHasShadow(false);
    }
}

/// Places the brief countdown above macOS system UI. `alwaysOnTop` maps to a
/// floating AppKit level, which remains below the menu bar and Dock even when
/// the window itself spans the monitor's complete bounds.
#[cfg(target_os = "macos")]
fn configure_countdown_overlay(win: &tauri::WebviewWindow) {
    use objc2_app_kit::{NSScreenSaverWindowLevel, NSWindow};

    let Ok(pointer) = win.ns_window() else {
        return;
    };
    if pointer.is_null() {
        return;
    }
    let window = unsafe { &*pointer.cast::<NSWindow>() };
    window.setLevel(NSScreenSaverWindowLevel);
}

#[cfg(not(target_os = "macos"))]
fn configure_countdown_overlay(_win: &tauri::WebviewWindow) {}

/// Uses the Windows compositor to omit a native window from screen capture.
/// This is defense-in-depth for the CSS/native resize sequencing and also
/// keeps the Kelios settings window out of recordings.
fn set_window_capture_excluded(win: &tauri::WebviewWindow, excluded: bool) -> bool {
    set_window_capture_excluded_impl(win, excluded, false)
}

fn require_window_capture_excluded(win: &tauri::WebviewWindow) -> bool {
    set_window_capture_excluded_impl(win, true, true)
}

fn capture_exclusion_enabled(label: &str, excluded: bool, required: bool) -> bool {
    #[cfg(debug_assertions)]
    {
        let mut settings = DEV_VISIBILITY.lock().unwrap();
        settings.capture_requests.insert(label.to_owned(), (excluded, required));
        resolve_capture_exclusion(true, excluded, required, settings.capture_overrides.get(label).copied())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = label;
        resolve_capture_exclusion(false, excluded, required, None)
    }
}

#[cfg(target_os = "windows")]
fn set_window_capture_excluded_impl(
    win: &tauri::WebviewWindow,
    excluded: bool,
    required: bool,
) -> bool {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
    };
    let Ok(tauri_hwnd) = win.hwnd() else {
        return false;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let affinity = if capture_exclusion_enabled(win.label(), excluded, required) {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    if unsafe { SetWindowDisplayAffinity(hwnd, affinity) }.is_err() {
        eprintln!("could not set capture affinity for window {}", win.label());
        false
    } else {
        true
    }
}

#[cfg(target_os = "macos")]
fn set_window_capture_excluded_impl(
    win: &tauri::WebviewWindow,
    excluded: bool,
    required: bool,
) -> bool {
    use objc2_app_kit::{NSWindow, NSWindowSharingType};

    let Ok(pointer) = win.ns_window() else {
        return false;
    };
    if pointer.is_null() {
        return false;
    }
    let window = unsafe { &*pointer.cast::<NSWindow>() };
    window.setSharingType(
        if capture_exclusion_enabled(win.label(), excluded, required) {
            NSWindowSharingType::None
        } else {
            NSWindowSharingType::ReadOnly
        },
    );
    true
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn set_window_capture_excluded_impl(
    _win: &tauri::WebviewWindow,
    _excluded: bool,
    _required: bool,
) -> bool {
    false
}

/// Shows (and positions) the floating camera bubble. The bubble is
/// owned by the settings UI: it appears when a camera is picked and
/// stays up through recordings.
#[tauri::command]
fn show_bubble_window(
    corner: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    if app.get_webview_window("cam-bubble").is_none() {
        return OpResult::err(String::from(
            "bubble window missing — rebuild the app to pick up the new window",
        ));
    }
    let bubble = state.3.lock().unwrap();
    let (width, height) = bubble_window_dimensions(&bubble);
    drop(bubble);
    show_bubble(&app, corner.as_deref().unwrap_or("br"), width, height);
    OpResult::ok(())
}

/// Resizes the native bubble window while keeping its center fixed and inside
/// the primary monitor's work area.
fn apply_bubble_dimensions(
    win: &tauri::WebviewWindow,
    old_dimensions: (f64, f64),
    new_dimensions: (f64, f64),
) {
    if old_dimensions == new_dimensions {
        return;
    }
    let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
    let current = win.outer_position().ok();
    let _ = win.set_size(tauri::Size::Logical(tauri::LogicalSize {
        width: new_dimensions.0,
        height: new_dimensions.1,
    }));
    if let Some(position) = current {
        let shift_x = ((new_dimensions.0 - old_dimensions.0) * scale * 0.5).round() as i32;
        let shift_y = ((new_dimensions.1 - old_dimensions.1) * scale * 0.5).round() as i32;
        #[cfg(target_os = "windows")]
        let (ox, oy, ow, oh) = {
            let center_x = position.x + ((old_dimensions.0 * scale) * 0.5).round() as i32;
            let center_y = position.y + ((old_dimensions.1 * scale) * 0.5).round() as i32;
            work_area_near(center_x, center_y)
        };
        #[cfg(not(target_os = "windows"))]
        let (ox, oy, ow, oh) = win
            .current_monitor()
            .ok()
            .flatten()
            .map(|monitor| {
                let work_area = monitor.work_area();
                (
                    work_area.position.x,
                    work_area.position.y,
                    work_area.size.width,
                    work_area.size.height,
                )
            })
            .unwrap_or_else(work_area);
        let new_width = (new_dimensions.0 * scale).round() as i32;
        let new_height = (new_dimensions.1 * scale).round() as i32;
        let max_x = (ox + ow as i32 - new_width).max(ox);
        let max_y = (oy + oh as i32 - new_height).max(oy);
        let x = (position.x - shift_x).clamp(ox, max_x);
        let y = (position.y - shift_y).clamp(oy, max_y);
        let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
    }
}

/// Changes only the bubble's bounds, preserving the exact desktop origin.
/// Shape changes alter the preview's aspect ratio, but must not make a
/// carefully positioned preview jump across the screen.
fn apply_bubble_shape_dimensions(win: &tauri::WebviewWindow, dimensions: (f64, f64)) {
    let position = win.outer_position().ok();
    let _ = win.set_size(tauri::Size::Logical(tauri::LogicalSize {
        width: dimensions.0,
        height: dimensions.1,
    }));
    if let Some(position) = position {
        let _ = win.set_position(tauri::Position::Physical(position));
    }
}

/// Changes size without restarting camera capture, so it remains immediate
/// during recording.
#[tauri::command]
fn resize_camera_bubble(
    delta: i32,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<BubbleAppearance> {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return OpResult::err("camera bubble window is unavailable");
    };
    let mut bubble = state.3.lock().unwrap();
    let old_index = bubble.size_index.min(CIRCLE_SIZES.len() - 1);
    let new_index =
        (old_index as i32 + delta.signum()).clamp(0, CIRCLE_SIZES.len() as i32 - 1) as usize;
    let old_dimensions = bubble_window_dimensions(&bubble);
    bubble.size_index = new_index;
    let new_dimensions = bubble_window_dimensions(&bubble);
    let appearance = bubble_appearance(&bubble);
    drop(bubble);

    apply_bubble_dimensions(&win, old_dimensions, new_dimensions);
    record_camera_layout_change(&win, &state, &appearance);
    let mut preferences = state.15.lock().unwrap();
    preferences.camera_size_index = appearance.size_index;
    let _ = write_preferences(&app, &preferences);
    OpResult::ok(appearance)
}

/// Cycles through circle, landscape rectangle, and portrait rectangle.
#[tauri::command]
fn toggle_camera_shape(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<BubbleAppearance> {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return OpResult::err("camera bubble window is unavailable");
    };
    let mut bubble = state.3.lock().unwrap();
    bubble.shape = bubble.shape.next();
    let new_dimensions = bubble_window_dimensions(&bubble);
    let appearance = bubble_appearance(&bubble);
    drop(bubble);

    apply_bubble_shape_dimensions(&win, new_dimensions);
    record_camera_layout_change(&win, &state, &appearance);
    let mut preferences = state.15.lock().unwrap();
    preferences.camera_shape = appearance.shape;
    let _ = write_preferences(&app, &preferences);
    OpResult::ok(appearance)
}

#[tauri::command]
fn get_bubble_appearance(state: State<AppState>) -> BubbleAppearance {
    bubble_appearance(&state.3.lock().unwrap())
}

#[tauri::command]
async fn set_camera_bubble_appearance(
    shape: CameraShape,
    size_index: usize,
    app: tauri::AppHandle,
) -> OpResult<BubbleAppearance> {
    let access = native_feature_access(&app).await;
    let state = app.state::<AppState>();
    if shape != CameraShape::Circle && state.3.lock().unwrap().shape != shape {
        if let Err(e) = access.require(feature_policy::Feature::AdvancedCamera) { return OpResult::err(e); }
    }
    let Some(window) = app.get_webview_window("cam-bubble") else {
        return OpResult::err("camera bubble window is unavailable");
    };
    let mut bubble = state.3.lock().unwrap();
    let old_dimensions = bubble_window_dimensions(&bubble);
    let shape_changed = bubble.shape != shape;
    bubble.shape = shape;
    bubble.size_index = size_index.min(CIRCLE_SIZES.len() - 1);
    let new_dimensions = bubble_window_dimensions(&bubble);
    let appearance = bubble_appearance(&bubble);
    drop(bubble);
    if shape_changed {
        apply_bubble_shape_dimensions(&window, new_dimensions);
    } else {
        apply_bubble_dimensions(&window, old_dimensions, new_dimensions);
    }
    record_camera_layout_change(&window, &state, &appearance);
    OpResult::ok(appearance)
}

/// Adds/removes the idle controller and adjusts the transparent native window
/// before capture starts/after it ends.
fn set_bubble_controls_visible(app: &tauri::AppHandle, state: &State<AppState>, visible: bool) {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return;
    };
    let visible = visible || dev_keep_camera_controls_visible();
    let was_visible = win.is_visible().unwrap_or(false);
    // Exclude first. When recording starts, exclusion is lifted only after
    // the controller has been hidden, resized away, and repainted.
    set_window_capture_excluded(&win, true);
    let script = if visible {
        "document.documentElement.classList.remove('bubble-recording')"
    } else {
        "document.documentElement.classList.add('bubble-recording')"
    };
    let _ = win.eval(script);
    let mut bubble = state.3.lock().unwrap();
    if bubble.controls_visible == visible {
        return;
    }
    bubble.controls_visible = visible;
    let new_dimensions = bubble_window_dimensions(&bubble);
    drop(bubble);

    if !visible && was_visible {
        let _ = win.hide();
    }
    // The controller is below the preview. Adding/removing it must not move
    // the preview's desktop origin or clamp it onto a different position.
    apply_bubble_shape_dimensions(&win, new_dimensions);
    if !visible && was_visible {
        // Give WebView one paint while hidden. Capture starts only after this
        // function returns, so the idle controller cannot leak into frame 1.
        std::thread::sleep(std::time::Duration::from_millis(34));
        let _ = win.show();
    }
    if !visible {
        set_window_capture_excluded(&win, false);
    }
}

#[tauri::command]
fn hide_bubble_window(app: tauri::AppHandle) -> OpResult<()> {
    hide_bubble(&app);
    OpResult::ok(())
}

#[cfg(test)]
mod camera_capture_exclusion_tests {
    use super::*;

    #[test]
    fn camera_capture_defaults_follow_the_native_build_policy() {
        assert_eq!(capture_exclusion_enabled("cam-bubble", true, true), !cfg!(debug_assertions));
        assert!(!capture_exclusion_enabled("cam-bubble", false, true));
        assert!(resolve_capture_exclusion(false,true,true,Some(false)));
    }
}
