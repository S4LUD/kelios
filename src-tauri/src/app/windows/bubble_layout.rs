/// Logical widths for the small, medium, and large camera preview.
const CIRCLE_SIZES: [f64; 3] = [180.0, 240.0, 320.0];
const RECTANGLE_SIZES: [f64; 3] = [240.0, 320.0, 480.0];
const BUBBLE_CONTROLLER_HEIGHT: f64 = 56.0;

#[derive(Serialize)]
struct BubbleAppearance {
    shape: CameraShape,
    size_index: usize,
    width: u32,
    height: u32,
}

fn bubble_dimensions(size_index: usize, shape: CameraShape) -> (f64, f64) {
    let index = size_index.min(CIRCLE_SIZES.len() - 1);
    match shape {
        CameraShape::Circle => {
            let diameter = CIRCLE_SIZES[index];
            (diameter, diameter)
        }
        CameraShape::Rectangle => {
            let width = RECTANGLE_SIZES[index];
            (width, width * 9.0 / 16.0)
        }
        CameraShape::Portrait => {
            let height = RECTANGLE_SIZES[index];
            (height * 9.0 / 16.0, height)
        }
    }
}

fn bubble_window_dimensions(state: &BubbleState) -> (f64, f64) {
    let (width, preview_height) = bubble_dimensions(state.size_index, state.shape);
    let controller_height = if state.controls_visible {
        BUBBLE_CONTROLLER_HEIGHT
    } else {
        0.0
    };
    (width, preview_height + controller_height)
}

fn bubble_appearance(state: &BubbleState) -> BubbleAppearance {
    let index = state.size_index.min(CIRCLE_SIZES.len() - 1);
    let (width, height) = bubble_dimensions(index, state.shape);
    BubbleAppearance {
        shape: state.shape,
        size_index: index,
        width: width.round() as u32,
        height: height.round() as u32,
    }
}

#[cfg(test)]
mod bubble_tests {
    use super::*;

    #[test]
    fn circle_sizes_are_square() {
        for (index, expected_width) in CIRCLE_SIZES.iter().enumerate() {
            let (width, height) = bubble_dimensions(index, CameraShape::Circle);
            assert_eq!(width, height);
            assert_eq!(width, *expected_width);
        }
    }

    #[test]
    fn rectangle_sizes_are_sixteen_by_nine() {
        for (index, expected_width) in RECTANGLE_SIZES.iter().enumerate() {
            let (width, height) = bubble_dimensions(index, CameraShape::Rectangle);
            assert_eq!(width, *expected_width);
            assert!((width / height - 16.0 / 9.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn portrait_rectangle_sizes_are_rotated_sixteen_by_nine() {
        for (index, expected_height) in RECTANGLE_SIZES.iter().enumerate() {
            let (width, height) = bubble_dimensions(index, CameraShape::Portrait);
            assert_eq!(height, *expected_height);
            assert!((height / width - 16.0 / 9.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn controls_live_below_the_preview_only_while_idle() {
        let mut state = BubbleState::default();
        let (_, preview_height) = bubble_dimensions(state.size_index, state.shape);
        assert_eq!(
            bubble_window_dimensions(&state).1,
            preview_height + BUBBLE_CONTROLLER_HEIGHT
        );
        state.controls_visible = false;
        assert_eq!(bubble_window_dimensions(&state).1, preview_height);
    }

    #[test]
    fn default_and_explicit_first_camera_have_the_same_identity() {
        let devices = vec![
            kelios_engine::CameraDevice {
                id: String::from("camera-a"),
                name: String::from("Camera A"),
            },
            kelios_engine::CameraDevice {
                id: String::from("camera-b"),
                name: String::from("Camera B"),
            },
        ];
        let default_id = select_camera_id(None, &devices).unwrap();
        let explicit_id = select_camera_id(Some("CAMERA-A"), &devices).unwrap();
        assert_eq!(default_id, explicit_id);
    }

    #[test]
    fn unavailable_explicit_camera_is_rejected() {
        let devices = vec![kelios_engine::CameraDevice {
            id: String::from("camera-a"),
            name: String::from("Camera A"),
        }];
        assert!(select_camera_id(Some("camera-b"), &devices).is_err());
    }

    #[test]
    fn browser_frame_conversion_swaps_only_red_and_blue() {
        let mut rgba = Vec::new();
        extend_rgba_from_bgra(&mut rgba, &[3, 2, 1, 255, 30, 20, 10, 128]);
        assert_eq!(rgba, [1, 2, 3, 255, 10, 20, 30, 128]);
    }

    #[test]
    fn editor_history_is_bounded_and_project_scoped() {
        let mut history = EditorHistory::default();
        history.reset("first-project");
        for index in 0..=MAX_EDITOR_HISTORY {
            history.push_undo(EditorHistoryEntry {
                project: ProjectManifest::new(format!("edit-{index}"), 1.0, 30),
                label: format!("Edit {index}"),
            });
        }
        assert_eq!(history.undo.len(), MAX_EDITOR_HISTORY);
        assert_eq!(history.undo.first().unwrap().project.project_id, "edit-1");
        history.push_redo(EditorHistoryEntry {
            project: ProjectManifest::new("redo", 1.0, 30),
            label: String::from("Redo edit"),
        });

        history.ensure_project("second-project");
        assert_eq!(history.output_path, "second-project");
        assert!(history.undo.is_empty());
        assert!(history.redo.is_empty());
    }

    #[test]
    fn editor_history_restores_selected_points_and_keeps_redo_order() {
        let mut history = EditorHistory::default();
        history.reset("project");
        for index in 0..3 {
            history.push_undo(EditorHistoryEntry {
                project: ProjectManifest::new(format!("state-{index}"), 1.0, 30),
                label: format!("edit-{index}"),
            });
        }
        let current = ProjectManifest::new("state-3", 1.0, 30);
        let restored = history.restore_steps(current, true, 2).unwrap();
        assert_eq!(restored.project_id, "state-1");
        assert_eq!(history.undo.len(), 1);
        assert_eq!(history.redo.len(), 2);

        let redone = history.restore_steps(restored, false, 2).unwrap();
        assert_eq!(redone.project_id, "state-3");
        assert_eq!(history.undo.len(), 3);
        assert!(history.redo.is_empty());
    }
}

/// Primary-monitor work area (excludes the taskbar) in physical px:
/// (origin_x, origin_y, width, height). Falls back to the full primary
/// monitor when the query fails.
#[cfg(target_os = "windows")]
fn work_area() -> (i32, i32, u32, u32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY},
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcWork;
            return (
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            );
        }
    }
    (0, 0, 1920, 1040)
}

#[cfg(not(target_os = "windows"))]
fn work_area() -> (i32, i32, u32, u32) {
    // Tauri monitor geometry is used by callers for scale; this conservative
    // fallback is replaced by the nearest-monitor values during interaction.
    (0, 0, 1920, 1080)
}

/// Work area for whichever monitor contains (or is nearest to) a physical
/// screen point. This keeps resizing usable after dragging to another monitor.
#[cfg(target_os = "windows")]
fn work_area_near(x: i32, y: i32) -> (i32, i32, u32, u32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcWork;
            return (
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            );
        }
    }
    work_area()
}

/// Full physical bounds for the monitor nearest a desktop point. Unlike the
/// work-area helper this includes the taskbar, which is intentional for the
/// pre-recording screen cover.
#[cfg(target_os = "windows")]
fn monitor_bounds_near(x: i32, y: i32) -> (i32, i32, u32, u32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcMonitor;
            return (
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            );
        }
    }
    work_area()
}

#[cfg(not(target_os = "windows"))]
fn monitor_bounds_near(_x: i32, _y: i32) -> (i32, i32, u32, u32) {
    work_area()
}

fn resolve_capture_target_id(id: Option<&str>) -> Result<kelios_engine::CaptureTarget, String> {
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Err(String::from("choose a display or application window"));
    };
    kelios_engine::resolve_capture_target(Some(id)).map_err(|err| format!("{err:#}"))
}
