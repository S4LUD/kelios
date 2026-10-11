use super::*;

#[component]
pub(super) fn RecorderModeBar(
    dev_recording_access: bool,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    mut capture_target: Signal<String>,
    capture_region: Signal<Option<CaptureRegionSelection>>,
    camera_devices: Signal<Vec<CameraDevice>>,
    microphone_devices: Signal<Vec<AudioDevice>>,
    mut camera_device: Signal<String>,
    mut microphone_device: Signal<String>,
    mut microphone_enabled: Signal<bool>,
    status: Signal<StatusInfo>,
    busy: Signal<bool>,
    mut error: Signal<String>,
    actions: RecorderActionState,
    on_open_source_picker: EventHandler<String>,
) -> Element {
    let mut menu_open = use_signal(String::new);
    let source_busy = use_signal(|| false);
    let current = status.read().clone();
    let recording_locked = current.recording && !dev_recording_access;
    let selected_kind = capture_targets
        .read()
        .iter()
        .find(|target| target.id == *capture_target.read())
        .map(|target| target.kind.clone())
        .unwrap_or_default();
    let camera_active = if current.recording {
        current.camera_enabled
    } else {
        !camera_device.read().is_empty()
    };
    let microphone_active = if current.recording {
        current.mic_enabled && !current.mic_muted
    } else {
        *microphone_enabled.read()
    };
    let open_display_picker = on_open_source_picker;
    let open_window_picker = on_open_source_picker;
    let area_active = capture_region.read().is_some();

    rsx! {
        nav { class: if menu_open.read().is_empty() { "recorder-mode-bar" } else { "recorder-mode-bar menu-open" }, aria_label: "Recording sources",
            onkeydown:move |event|{if !menu_open.peek().is_empty()&&event.key()==Key::Escape {event.stop_propagation();menu_open.set(String::new());}},
            if !menu_open.read().is_empty() {
                button { class: "recorder-source-menu-dismiss", aria_label: "Close source menu", onclick: move |_| menu_open.set(String::new()) }
            }
            ModeButton { label: "Choose display", active: !area_active && selected_kind == "display", disabled: busy() || recording_locked, onclick: move |_| { menu_open.set(String::new()); open_display_picker.call(String::from("display")); }, Monitor { size: 27, stroke_width: 2 } }
            ModeButton { label: "Choose window", active: !area_active && selected_kind == "window", disabled: busy() || recording_locked, onclick: move |_| { menu_open.set(String::new()); open_window_picker.call(String::from("window")); }, AppWindow { size: 27, stroke_width: 2 } }
            ModeButton { label: "Choose area", active: area_active, disabled: busy() || recording_locked, onclick: move |_| { menu_open.set(String::new()); select_recording_area(current.recording, capture_targets, capture_target, capture_region, busy, error, actions, dev_recording_access); }, Scan { size: 27, stroke_width: 2 } }
            SourceModeButton {
                kind: "camera",
                label: if camera_active { "Turn camera off" } else { "Turn camera on" },
                active: camera_active,
                disabled: busy() || source_busy(),
                menu_open,
                on_toggle: move |_| { menu_open.set(String::new()); toggle_recorder_camera(status, camera_devices, camera_device, source_busy, error); },
                icon: rsx! { if camera_active { Camera { size: 28, stroke_width: 2 } } else { CameraOff { size: 28, stroke_width: 2 } } },
                menu: rsx! { SourceMenu {
                    title: "Camera source", kind: "camera",
                    disabled: source_busy(), selected: camera_device,
                    camera_devices, microphone_devices,
                    on_select: move |value| {
                        if current.recording {
                            set_recorder_camera_source(value, camera_device, source_busy, error);
                        } else {
                            camera_device.set(value);
                            error.set(String::new());
                        }
                        menu_open.set(String::new());
                    }
                } }
            }
            SourceModeButton {
                kind: "microphone",
                label: if microphone_active { "Mute microphone" } else { "Unmute microphone" },
                active: microphone_active,
                disabled: busy() || source_busy() || (recording_locked && !current.mic_enabled),
                menu_open,
                on_toggle: move |_| { menu_open.set(String::new()); toggle_recorder_microphone(status, microphone_enabled, source_busy, error); },
                icon: rsx! { if microphone_active { Mic { size: 28, stroke_width: 2 } } else { MicOff { size: 28, stroke_width: 2 } } },
                menu: rsx! { SourceMenu {
                    title: "Microphone source", kind: "microphone",
                    disabled: recording_locked || source_busy(), selected: microphone_device,
                    camera_devices, microphone_devices,
                    on_select: move |value| {
                        microphone_device.set(value);
                        microphone_enabled.set(true);
                        error.set(String::new());
                        menu_open.set(String::new());
                    }
                } }
            }
        }
    }
}

pub(super) fn select_recording_area(
    recording: bool,
    capture_targets: Signal<Vec<CaptureTargetInfo>>,
    capture_target: Signal<String>,
    mut capture_region: Signal<Option<CaptureRegionSelection>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    actions: RecorderActionState,
    dev_recording_access: bool,
) {
    if (recording && !dev_recording_access) || busy() {
        return;
    }
    capture_region.set(None);
    let initial_region = None;
    let selected_display = capture_targets
        .read()
        .iter()
        .find(|target| target.id == *capture_target.read() && target.kind == "display")
        .map(|target| target.id.clone());
    let display_id = selected_display;
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&BeginAreaPickerArgs {
            display_id,
            initial_region,
        })
        .unwrap();
        let raw = invoke("begin_area_selection", args).await;
        let request_id = match serde_wasm_bindgen::from_value::<AreaPickerStartResp>(raw) {
            Ok(response) if response.ok => match response.data {
                Some(request_id) => request_id,
                None => {
                    error.set(String::from("Area selector did not return a request."));
                    busy.set(false);
                    return;
                }
            },
            Ok(response) => {
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not open the area selector.")),
                );
                busy.set(false);
                return;
            }
            Err(_) => {
                error.set(String::from("Unexpected area selector response."));
                busy.set(false);
                return;
            }
        };

        let start_after_selection = loop {
            sleep_ms(50).await;
            let raw = invoke("take_area_selection_result", JsValue::UNDEFINED).await;
            let Ok(result) = serde_wasm_bindgen::from_value::<AreaPickerPoll>(raw) else {
                error.set(String::from("Could not read the selected area."));
                break false;
            };
            if !result.completed || result.request_id != request_id {
                continue;
            }
            let should_start = result.selection.is_some();
            if let Some(selection) = result.selection {
                capture_region.set(Some(selection));
            }
            break should_start;
        };
        busy.set(false);
        if start_after_selection && !recording {
            start_recording(actions).await;
            if !actions.error.read().is_empty() {
                let _ = invoke("dismiss_area_selection_boundary", JsValue::UNDEFINED).await;
            }
        }
    });
}

#[component]
fn ModeButton(
    label: String,
    active: bool,
    disabled: bool,
    onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    rsx! { button { class: if active { "recorder-mode active" } else { "recorder-mode" }, aria_label: "{label}", title: "{label}", disabled, onclick: move |event| onclick.call(event), {children} } }
}

#[component]
fn SourceModeButton(
    kind: &'static str,
    label: String,
    active: bool,
    disabled: bool,
    menu_open: Signal<String>,
    on_toggle: EventHandler<MouseEvent>,
    icon: Element,
    menu: Element,
) -> Element {
    let mut menu_open = menu_open;
    let expanded = menu_open.read().as_str() == kind;
    rsx! {
        div { class: "recorder-source-mode",
            ModeButton { label, active, disabled, onclick: move |event| on_toggle.call(event), {icon} }
            button {
                class: if expanded { "recorder-source-chevron active" } else { "recorder-source-chevron" },
                aria_label: "Choose {kind} source", title: "Choose {kind} source",
                aria_expanded: expanded, disabled,
                onclick: move |event| {
                    event.stop_propagation();
                    if expanded { menu_open.set(String::new()); } else { menu_open.set(String::from(kind)); }
                },
                ChevronUp { size: 12, stroke_width: 2 }
            }
            if expanded { {menu} }
        }
    }
}

#[component]
fn SourceMenu(
    title: &'static str,
    kind: &'static str,
    disabled: bool,
    selected: Signal<String>,
    camera_devices: Signal<Vec<CameraDevice>>,
    microphone_devices: Signal<Vec<AudioDevice>>,
    on_select: EventHandler<String>,
) -> Element {
    rsx! {
        div { class: "recorder-source-menu recorder-source-menu-{kind} dropdown-menu", role: "listbox", aria_label: "{title}",
            strong {class:"dropdown-title", "{title}" }
            if disabled {
                small { "Source cannot be changed during recording." }
            } else if kind == "camera" {
                SourceOption { label: "System default", value: "__default__", selected, on_select }
                for device in camera_devices.read().iter() {
                    SourceOption { label: device.name.clone(), value: device.id.clone(), selected, on_select }
                }
            } else {
                SourceOption { label: "System default", value: "", selected, on_select }
                for device in microphone_devices.read().iter() {
                    SourceOption { label: device.name.clone(), value: device.id.clone(), selected, on_select }
                }
            }
        }
    }
}

#[component]
fn SourceOption(
    label: String,
    value: String,
    selected: Signal<String>,
    on_select: EventHandler<String>,
) -> Element {
    // Camera-off is an empty device value, not a distinct source choice.
    // Show the default source without changing camera enabled state.
    let checked = recorder_source_selected(selected.read().as_str(), &value);
    rsx! {
        button {
            class: "dropdown-option",
            role: "option",
            aria_selected: checked,
            title: "{label}",
            onclick: move |_| on_select.call(value.clone()),
            span { "{label}" }
            DropdownCheck {selected:checked}
        }
    }
}

fn recorder_source_selected(selected: &str, option: &str) -> bool {
    selected == option || (selected.is_empty() && option == "__default__")
}

#[cfg(test)]
mod source_selection_tests {
    use super::recorder_source_selected;
    #[test]
    fn unset_source_checks_default_without_checking_explicit_devices() {
        assert!(recorder_source_selected("", "__default__"));
        assert!(recorder_source_selected("", ""));
        assert!(!recorder_source_selected("", "camera-id"));
        assert!(recorder_source_selected("__default__", "__default__"));
        assert!(recorder_source_selected("camera-id", "camera-id"));
        assert!(!recorder_source_selected("camera-id", "__default__"));
    }
}

fn toggle_recorder_camera(
    status: Signal<StatusInfo>,
    camera_devices: Signal<Vec<CameraDevice>>,
    mut camera_device: Signal<String>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
) {
    if status.read().recording {
        let enabled = !status.read().camera_enabled;
        spawn(async move {
            busy.set(true);
            let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs { enabled }).unwrap();
            apply_source_result(invoke("set_recording_camera_enabled", args).await, error);
            busy.set(false);
        });
    } else if camera_device.read().is_empty() {
        if camera_devices.read().is_empty() {
            error.set(String::from("No camera detected."));
        } else {
            camera_device.set(String::from("__default__"));
            error.set(String::new());
        }
    } else {
        camera_device.set(String::new());
        error.set(String::new());
    }
}

fn toggle_recorder_microphone(
    status: Signal<StatusInfo>,
    mut microphone_enabled: Signal<bool>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
) {
    if status.read().recording {
        let muted = !status.read().mic_muted;
        spawn(async move {
            busy.set(true);
            let args = serde_wasm_bindgen::to_value(&RecordingMicMuteArgs { muted }).unwrap();
            apply_source_result(invoke("set_recording_microphone_muted", args).await, error);
            busy.set(false);
        });
    } else {
        let enabled = !*microphone_enabled.read();
        microphone_enabled.set(enabled);
        error.set(String::new());
    }
}

fn apply_source_result(raw: JsValue, mut error: Signal<String>) {
    match serde_wasm_bindgen::from_value::<Ack>(raw) {
        Ok(response) if response.ok => error.set(String::new()),
        Ok(response) => error.set(
            response
                .error
                .unwrap_or_else(|| String::from("Could not update the recording source.")),
        ),
        Err(_) => error.set(String::from("Unexpected recording source response.")),
    }
}

fn set_recorder_camera_source(
    device: String,
    mut camera_device: Signal<String>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
) {
    spawn(async move {
        if busy() {
            return;
        }
        busy.set(true);
        let requested = (device != "__default__").then_some(device.clone());
        let args = serde_wasm_bindgen::to_value(&DeviceArgs { device: requested }).unwrap();
        match serde_wasm_bindgen::from_value::<Ack>(
            invoke("set_recording_camera_device", args).await,
        ) {
            Ok(response) if response.ok => {
                camera_device.set(device);
                error.set(String::new());
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not change the camera source.")),
            ),
            Err(_) => error.set(String::from("Unexpected camera source response.")),
        }
        busy.set(false);
    });
}
