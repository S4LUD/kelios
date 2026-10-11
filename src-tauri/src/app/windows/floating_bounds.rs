// Use physical outer bounds and monitor work areas (not full display bounds),
// so transparent host margins and taskbars on any edge are accounted for.
fn recording_toolbar_window(label: &str) -> bool {
    matches!(
        label,
        "recording-controls"
            | "camera-controls-menu"
            | "microphone-controls-menu"
            | "recording-delete-confirmation"
    )
}

fn floating_work_area(window: &tauri::WebviewWindow) -> Option<(i32, i32, u32, u32)> {
    // During a captured drag, follow the pointer's monitor. Choosing only
    // the window's current monitor can pin a clamped toolbar to one display
    // before its center ever crosses the shared edge.
    #[cfg(target_os = "windows")]
    let drag_monitor = {
        use windows::Win32::{
            Foundation::POINT,
            UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, VK_LBUTTON},
            UI::WindowsAndMessaging::{GetAncestor, GetCursorPos, GA_ROOT},
        };
        let mut pointer = POINT::default();
        let owns_drag = window.label() == "recording-controls"
            && window.hwnd().ok().is_some_and(|hwnd| unsafe {
                let capture = GetCapture();
                !capture.0.is_null()
                    && GetAncestor(capture, GA_ROOT).0 == hwnd.0.cast()
                    && GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
                    && GetCursorPos(&mut pointer).is_ok()
            });
        if owns_drag {
            window
                .monitor_from_point(f64::from(pointer.x), f64::from(pointer.y))
                .ok()
                .flatten()
        } else {
            None
        }
    };
    #[cfg(not(target_os = "windows"))]
    let drag_monitor: Option<tauri::Monitor> = None;
    let monitor = drag_monitor.or_else(|| window.current_monitor().ok().flatten())?;
    let area = monitor.work_area();
    (area.size.width > 0 && area.size.height > 0).then_some((
        area.position.x,
        area.position.y,
        area.size.width,
        area.size.height,
    ))
}

fn clamp_floating_position(
    position: tauri::PhysicalPosition<i32>,
    size: tauri::PhysicalSize<u32>,
    area: (i32, i32, u32, u32),
) -> tauri::PhysicalPosition<i32> {
    if area.2 == 0 || area.3 == 0 {
        return position;
    }
    let left = i64::from(area.0);
    let top = i64::from(area.1);
    let right = (left + i64::from(area.2) - i64::from(size.width)).max(left);
    let bottom = (top + i64::from(area.3) - i64::from(size.height)).max(top);
    tauri::PhysicalPosition::new(
        i64::from(position.x).clamp(left, right) as i32,
        i64::from(position.y).clamp(top, bottom) as i32,
    )
}

fn attached_popup_position(
    x: i32,
    parent: tauri::PhysicalPosition<i32>,
    parent_size: tauri::PhysicalSize<u32>,
    popup_size: tauri::PhysicalSize<u32>,
    gap: i32,
    area: (i32, i32, u32, u32),
) -> tauri::PhysicalPosition<i32> {
    let above = i64::from(parent.y) - i64::from(popup_size.height) - i64::from(gap.max(0));
    let y = if above >= i64::from(area.1) {
        above
    } else {
        i64::from(parent.y) + i64::from(parent_size.height) + i64::from(gap.max(0))
    };
    clamp_floating_position(
        tauri::PhysicalPosition::new(x, y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32),
        popup_size,
        area,
    )
}

fn keep_recording_toolbar_visible(window: &tauri::WebviewWindow) {
    if !recording_toolbar_window(window.label())
        || !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(false)
    {
        return;
    }
    let (Ok(position), Ok(size), Some(area)) = (
        window.outer_position(),
        window.outer_size(),
        floating_work_area(window),
    ) else {
        return;
    };
    let clamped = clamp_floating_position(position, size, area);
    // A correction generates another move event. No-op when already inside
    // the bounds; use current native position, never a stale event snapshot.
    if clamped != position && window.set_position(clamped).is_err() {
        eprintln!("Could not keep recording toolbar inside monitor work area");
    }
}

#[cfg(test)]
mod floating_toolbar_bounds_tests {
    use super::*;
    #[test]
    fn taskbars_on_all_edges_keep_outer_toolbar_bounds_visible() {
        for area in [
            (0, 0, 1920, 1032),
            (0, 48, 1920, 1032),
            (48, 0, 1872, 1080),
            (0, 0, 1872, 1080),
        ] {
            let size = tauri::PhysicalSize::new(410, 64);
            for proposed in [(-100, -100), (1900, 1070), (900, 1020), (10, 10)] {
                let p = clamp_floating_position(
                    tauri::PhysicalPosition::new(proposed.0, proposed.1),
                    size,
                    area,
                );
                assert!(p.x >= area.0 && p.y >= area.1);
                assert!(i64::from(p.x) + 410 <= i64::from(area.0) + i64::from(area.2));
                assert!(i64::from(p.y) + 64 <= i64::from(area.1) + i64::from(area.3));
                assert_eq!(clamp_floating_position(p, size, area), p);
            }
        }
    }
    #[test]
    fn negative_monitor_origins_and_scaled_physical_sizes_are_preserved() {
        for scale in [1, 2, 3] {
            let area = (-3840, -2160, 3840, 2088);
            let size = tauri::PhysicalSize::new(410 * scale, 64 * scale);
            let p = clamp_floating_position(tauri::PhysicalPosition::new(-20, -80), size, area);
            assert_eq!(p.x, -(size.width as i32));
            assert_eq!(p.y, -72 - size.height as i32);
        }
    }
    #[test]
    fn popups_flip_below_top_edge_and_stay_above_bottom_taskbar() {
        let area = (0, 48, 1920, 984);
        let controls = tauri::PhysicalSize::new(410, 64);
        let popup = tauri::PhysicalSize::new(216, 210);
        assert_eq!(
            attached_popup_position(
                -10,
                tauri::PhysicalPosition::new(0, 48),
                controls,
                popup,
                6,
                area
            ),
            tauri::PhysicalPosition::new(0, 118)
        );
        assert_eq!(
            attached_popup_position(
                1900,
                tauri::PhysicalPosition::new(1510, 968),
                controls,
                popup,
                6,
                area
            ),
            tauri::PhysicalPosition::new(1704, 752)
        );
    }
    #[test]
    fn oversized_or_extreme_bounds_do_not_panic_or_loop() {
        let size = tauri::PhysicalSize::new(u32::MAX, u32::MAX);
        assert_eq!(
            clamp_floating_position(
                tauri::PhysicalPosition::new(i32::MAX, i32::MIN),
                size,
                (-100, -200, 50, 50)
            ),
            tauri::PhysicalPosition::new(-100, -200)
        );
        let p = tauri::PhysicalPosition::new(100, 200);
        assert_eq!(clamp_floating_position(p, size, (0, 0, 0, 0)), p);
    }
    #[test]
    fn only_recording_toolbar_hosts_are_constrained() {
        for name in [
            "recording-controls",
            "camera-controls-menu",
            "microphone-controls-menu",
            "recording-delete-confirmation",
        ] {
            assert!(recording_toolbar_window(name));
        }
        for name in [
            "main",
            "annotation-overlay",
            "countdown-overlay",
            "cam-bubble",
            "teleprompter",
            "invisible-notes",
        ] {
            assert!(!recording_toolbar_window(name));
        }
    }
}
