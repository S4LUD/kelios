// Screenshot-only developer mode. No camera start, settings edit or media write.
#[cfg(debug_assertions)]
fn set_dev_camera_appearance_pin(app: &tauri::AppHandle, enabled: bool) -> OpResult<()> {
    if !enabled {
        release_dev_camera_appearance_pin(app);
        close_recording_controls_menu(app, Some("camera-controls-menu"));
        return OpResult::ok(());
    }
    DEV_VISIBILITY.lock().unwrap().pin_camera_panel(true);
    // Anchor to the main window, not the bubble: inspecting the panel must not
    // require a running camera or disappear when the recorder hides the bubble.
    let result = open_camera_or_recording_menu("main", Some("camera".into()), None, app.clone());
    if !result.ok {
        release_dev_camera_appearance_pin(app);
        return result;
    }
    let Some(window) = app.get_webview_window("camera-controls-menu") else {
        release_dev_camera_appearance_pin(app);
        return OpResult::err("Camera Appearance panel is unavailable.");
    };
    if window.set_always_on_top(true).is_err()
        || !set_window_capture_excluded_impl(&window, true, true)
    {
        release_dev_camera_appearance_pin(app);
        close_recording_controls_menu(app, Some("camera-controls-menu"));
        return OpResult::err(
            "Could not pin Camera Appearance for screenshots. Previous capture policy restored.",
        );
    }
    OpResult::ok(())
}

fn release_dev_camera_appearance_pin(app: &tauri::AppHandle) {
    #[cfg(debug_assertions)]
    {
        let request = {
            let mut settings = DEV_VISIBILITY.lock().unwrap();
            if !settings.pin_camera_appearance {
                return;
            }
            settings.pin_camera_panel(false);
            settings
                .capture_requests
                .get("camera-controls-menu")
                .copied()
                .unwrap_or((true, true))
        };
        if let Some(window) = app.get_webview_window("camera-controls-menu") {
            let _ = set_window_capture_excluded_impl(&window, request.0, request.1);
        }
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = app;
    }
}

#[cfg(all(test, debug_assertions))]
mod camera_screenshot_pin_tests {
    use super::*;
    #[test]
    fn screenshot_pin_restores_exact_capture_override_and_changes_only_its_panel() {
        for previous in [None, Some(false), Some(true)] {
            let mut state = DevVisibilityState {
                keep_main_visible: false,
                keep_camera_controls_visible: false,
                pin_camera_appearance: false,
                camera_capture_before_pin: None,
                capture_overrides: Default::default(),
                capture_requests: Default::default(),
            };
            if let Some(value) = previous {
                state
                    .capture_overrides
                    .insert("camera-controls-menu".into(), value);
            }
            state
                .capture_overrides
                .insert("invisible-notes".into(), true);
            state.pin_camera_panel(true);
            state.pin_camera_panel(true); // Repeated enables must not lose the saved policy.
            assert!(state.pin_camera_appearance);
            assert_eq!(
                state.capture_overrides.get("camera-controls-menu"),
                Some(&false)
            );
            assert!(!state.keep_main_visible);
            assert!(!state.keep_camera_controls_visible);
            assert_eq!(state.capture_overrides.get("invisible-notes"), Some(&true));
            state.pin_camera_panel(false);
            state.pin_camera_panel(false);
            assert!(!state.pin_camera_appearance);
            assert_eq!(
                state.capture_overrides.get("camera-controls-menu").copied(),
                previous
            );
            assert_eq!(state.capture_overrides.get("invisible-notes"), Some(&true));
        }
    }
}
