// Session-only developer overrides. Release builds never allocate override state.
#[derive(Serialize)]
struct DevVisibilityControl {
    id: &'static str,
    label: &'static str,
    enabled: bool,
    group: &'static str,
}

#[derive(Serialize)]
struct DevVisibilitySnapshot {
    available: bool,
    controls: Vec<DevVisibilityControl>,
}

#[cfg(any(debug_assertions, test))]
const DEV_CAPTURE_WINDOWS: &[(&str, &str, bool)] = &[
    ("main", "Recorder and settings", false),
    ("cam-bubble", "Camera preview", true),
    ("recording-controls", "Recording controls", true),
    ("camera-controls-menu", "Camera appearance", true),
    ("microphone-controls-menu", "Microphone options", true),
    ("recording-delete-confirmation", "Delete confirmation", true),
    ("recording-preview", "Live recording preview", true),
    ("annotation-overlay", "Drawing tools", true),
    ("teleprompter", "Teleprompter", true),
    ("invisible-notes", "Invisible notes", true),
    ("live-transcript", "Live transcript", true),
    ("project-picker", "Project picker", false),
    ("countdown-overlay", "Countdown", false),
    ("area-selection-overlay", "Area picker", true),
];

#[cfg(debug_assertions)]
#[derive(Default)]
struct DevVisibilityState {
    keep_main_visible: bool,
    keep_camera_controls_visible: bool,
    pin_camera_appearance: bool,
    camera_capture_before_pin: Option<bool>,
    capture_overrides: std::collections::HashMap<String, bool>,
    capture_requests: std::collections::HashMap<String, (bool, bool)>,
}

#[cfg(debug_assertions)]
static DEV_VISIBILITY: std::sync::LazyLock<Mutex<DevVisibilityState>> =
    std::sync::LazyLock::new(|| Mutex::new(DevVisibilityState::default()));

fn dev_keep_main_visible() -> bool {
    #[cfg(debug_assertions)]
    {
        DEV_VISIBILITY.lock().unwrap().keep_main_visible
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

fn dev_keep_camera_controls_visible() -> bool {
    #[cfg(debug_assertions)]
    {
        DEV_VISIBILITY.lock().unwrap().keep_camera_controls_visible
    }
    #[cfg(not(debug_assertions))]
    {
        false
    }
}

fn dev_camera_appearance_pinned() -> bool {
    #[cfg(debug_assertions)]
    { DEV_VISIBILITY.lock().unwrap().pin_camera_appearance }
    #[cfg(not(debug_assertions))]
    { false }
}

#[cfg(debug_assertions)]
impl DevVisibilityState {
    fn pin_camera_panel(&mut self, enabled: bool) {
        if self.pin_camera_appearance == enabled { return; }
        if enabled {
            self.camera_capture_before_pin = self.capture_overrides.insert("camera-controls-menu".into(), false);
        } else if let Some(previous) = self.camera_capture_before_pin.take() {
            self.capture_overrides.insert("camera-controls-menu".into(), previous);
        } else {
            self.capture_overrides.remove("camera-controls-menu");
        }
        self.pin_camera_appearance = enabled;
    }
}

fn resolve_capture_exclusion(
    dev: bool,
    excluded: bool,
    _required: bool,
    override_value: Option<bool>,
) -> bool {
    if dev {
        // Every development toggle starts Off, including capture exclusion.
        // Release builds still honor the original requested privacy policy.
        override_value.unwrap_or(false)
    } else {
        excluded
    }
}

#[tauri::command]
fn get_dev_recording_visibility() -> OpResult<DevVisibilitySnapshot> {
    #[cfg(debug_assertions)]
    {
        let settings = DEV_VISIBILITY.lock().unwrap();
        let mut controls = vec![
            DevVisibilityControl {
                id: "keep-main-visible",
                label: "Keep recorder visible",
                enabled: settings.keep_main_visible,
                group: "desktop",
            },
            DevVisibilityControl {
                id: "keep-camera-controls-visible",
                label: "Keep camera controls visible",
                enabled: settings.keep_camera_controls_visible,
                group: "desktop",
            },
            DevVisibilityControl {
                id: "pin-camera-appearance",
                label: "Pin Camera Appearance for screenshots",
                enabled: settings.pin_camera_appearance,
                group: "desktop",
            },
        ];
        for &(id, label, required) in DEV_CAPTURE_WINDOWS {
            let (excluded, required) = settings
                .capture_requests
                .get(id)
                .copied()
                .unwrap_or((true, required));
            controls.push(DevVisibilityControl {
                id,
                label,
                enabled: resolve_capture_exclusion(
                    true,
                    excluded,
                    required,
                    settings.capture_overrides.get(id).copied(),
                ),
                group: "capture",
            });
        }
        OpResult::ok(DevVisibilitySnapshot {
            available: true,
            controls,
        })
    }
    #[cfg(not(debug_assertions))]
    {
        OpResult::ok(DevVisibilitySnapshot {
            available: false,
            controls: Vec::new(),
        })
    }
}

// Native build authority, not the WASM optimization profile. This grants
// development navigation only; release authority always remains unavailable.
#[tauri::command]
fn authorize_dev_project_browsing() -> OpResult<()> {
    if cfg!(debug_assertions) {
        OpResult::ok(())
    } else {
        OpResult::err("Developer project browsing is unavailable in release builds.")
    }
}

#[cfg(test)]
mod dev_project_browsing_tests {
    use super::*;
    #[test]
    fn project_browsing_permission_depends_on_native_build_mode() {
        let result = authorize_dev_project_browsing();
        assert_eq!(result.ok, cfg!(debug_assertions));
    }
}

#[tauri::command]
fn set_dev_recording_visibility(
    id: String,
    enabled: bool,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    #[cfg(not(debug_assertions))]
    {
        let _ = (id, enabled, app, state);
        OpResult::err("Developer recording controls are unavailable in release builds.")
    }
    #[cfg(debug_assertions)]
    {
        // Explicit debug controls may change during capture, but never race
        // startup. Production builds cannot reach this branch.
        let _recording = state.0.lock().unwrap();
        if state.7.load(Ordering::Acquire) != 0 {
            return OpResult::err(
                "Wait for the countdown before changing developer controls.",
            );
        }
        if id == "pin-camera-appearance" {
            return set_dev_camera_appearance_pin(&app, enabled);
        }
        if id == "camera-controls-menu" && dev_camera_appearance_pinned() {
            return OpResult::err("Turn off the Camera Appearance screenshot pin before changing its capture exclusion.");
        }
        let Some(&(_, _, required)) = DEV_CAPTURE_WINDOWS
            .iter()
            .find(|&&(label, _, _)| label == id)
        else {
            let mut settings = DEV_VISIBILITY.lock().unwrap();
            return match id.as_str() {
                "keep-main-visible" => {
                    settings.keep_main_visible = enabled;
                    OpResult::ok(())
                }
                "keep-camera-controls-visible" => {
                    settings.keep_camera_controls_visible = enabled;
                    OpResult::ok(())
                }
                _ => OpResult::err("Unknown developer visibility control."),
            };
        };
        let (previous, request) = {
            let mut settings = DEV_VISIBILITY.lock().unwrap();
            let request = settings
                .capture_requests
                .get(&id)
                .copied()
                .unwrap_or((true, required));
            (
                settings.capture_overrides.insert(id.clone(), enabled),
                request,
            )
        };
        if let Some(window) = app.get_webview_window(&id) {
            if !set_window_capture_excluded_impl(&window, request.0, request.1) {
                let mut settings = DEV_VISIBILITY.lock().unwrap();
                if let Some(value) = previous {
                    settings.capture_overrides.insert(id.clone(), value);
                } else {
                    settings.capture_overrides.remove(&id);
                }
                drop(settings);
                let _ = set_window_capture_excluded_impl(&window, request.0, request.1);
                return OpResult::err(
                    "Could not apply the window capture policy. The control was not changed.",
                );
            }
        }
        OpResult::ok(())
    }
}

#[cfg(test)]
mod dev_visibility_tests {
    use super::*;

    #[test]
    fn release_capture_policy_never_accepts_dev_overrides() {
        for excluded in [false, true] {
            for required in [false, true] {
                for override_value in [None, Some(false), Some(true)] {
                    assert_eq!(
                        resolve_capture_exclusion(false, excluded, required, override_value),
                        excluded
                    );
                }
            }
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn developer_desktop_controls_do_not_change_capture_or_each_other() {
        let mut settings = DevVisibilityState {
            keep_main_visible: true,
            keep_camera_controls_visible: true,
            pin_camera_appearance: false,
            camera_capture_before_pin: None,
            capture_overrides: Default::default(),
            capture_requests: Default::default(),
        };
        settings.keep_main_visible = false;
        assert!(settings.keep_camera_controls_visible);
        assert!(settings.capture_overrides.is_empty());
        settings.capture_overrides.insert("main".into(), true);
        assert!(!settings.keep_main_visible);
        assert!(settings.keep_camera_controls_visible);
        assert_eq!(settings.capture_overrides.get("teleprompter"), None);
    }

    #[test]
    fn dev_defaults_are_all_off_but_explicit_per_window_overrides_work() {
        assert!(!resolve_capture_exclusion(true, true, true, None));
        assert!(!resolve_capture_exclusion(true, true, false, None));
        assert!(!resolve_capture_exclusion(true, true, true, Some(false)));
        assert!(resolve_capture_exclusion(true, false, false, Some(true)));
        let mut overrides = std::collections::HashMap::new();
        overrides.insert("teleprompter", false);
        assert!(!resolve_capture_exclusion(
            true,
            true,
            true,
            overrides.get("teleprompter").copied()
        ));
        assert!(!resolve_capture_exclusion(
            true,
            true,
            true,
            overrides.get("invisible-notes").copied()
        ));
        let mut ids = std::collections::HashSet::new();
        for &(id, _, _) in DEV_CAPTURE_WINDOWS {
            assert!(ids.insert(id));
        }
    }

    #[cfg(debug_assertions)]
    #[test]
    fn every_developer_visibility_control_starts_off() {
        let state=DevVisibilityState::default();
        assert!(!state.keep_main_visible);
        assert!(!state.keep_camera_controls_visible);
        assert!(!state.pin_camera_appearance);
        assert!(state.capture_overrides.is_empty());
        for &(_,_,required) in DEV_CAPTURE_WINDOWS {
            assert!(!resolve_capture_exclusion(true,true,required,None));
        }
    }
}
