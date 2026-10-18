use super::*;
use lucide_dioxus::ScanSearch;

pub(super) fn RecordingControls() -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut busy = use_signal(|| false);
    let mut menu_open = use_signal(String::new);
    let mut zoom_error = use_signal(String::new);
    use_effect(move || {
        let listener = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::Event)>::new(move |_| {
            menu_open.set(String::new());
        });
        if let Some(window) = web_sys::window() {
            let _ = window.add_event_listener_with_callback(
                "kelios-controls-menu-closed",
                listener.as_ref().unchecked_ref(),
            );
        }
        listener.forget();
    });
    use_future(move || async move {
        super::overlays::set_transparent_document_background();
        loop {
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(
                invoke("get_status", JsValue::UNDEFINED).await,
            ) {
                if info.recording && !status.read().recording {
                    busy.set(false);
                    menu_open.set(String::new());
                    zoom_error.set(String::new());
                }
                status.set(info);
            }
            sleep_ms(80).await;
        }
    });
    let current = status.read().clone();
    let mic_active = current.mic_enabled && !current.mic_muted && current.mic_level > 0.002;
    rsx! {
        Stylesheets {}
        div { class: "floating-recording-shell",
            div { class: "floating-recording-pill", "data-tauri-drag-region": true,
                onclick: move |_| close_toolbar_menu(menu_open),
                onpointerenter: move |_| async move { set_cursor_suppressed(true).await; },
                onpointerleave: move |_| async move { set_cursor_suppressed(false).await; },
                div { class: "floating-recording-status", "data-tauri-drag-region": true, onmousedown: move |_| begin_controls_drag(menu_open), span { class: if current.paused { "recording-dot paused" } else { "recording-dot" } } span { class: "recording-time", "{fmt_duration(current.elapsed_ms)}" } }
                div { class: "floating-split-control",
                    IconControl { label: if !current.mic_enabled { "Turn microphone on" } else if current.mic_muted { "Unmute microphone" } else { "Mute microphone" }, class: if current.mic_muted || !current.mic_enabled { "mic muted" } else if mic_active { "mic active" } else { "mic" }, disabled: busy() || !current.recording, onclick: move |_| toggle_microphone(status, busy), if current.mic_muted || !current.mic_enabled { MicOff { size: 17, stroke_width: 2 } } else { Mic { size: 17, stroke_width: 2 } } }
                    MenuChevron { label: "Choose microphone", active: menu_open.read().as_str() == "microphone", disabled: busy() || !current.recording, onclick: move |event: MouseEvent| toggle_menu(menu_open, "microphone", event.data().client_coordinates().x) }
                }
                div { class: "floating-split-control",
                    IconControl { label: if current.camera_enabled { "Turn camera off" } else { "Turn camera on" }, class: if current.camera_enabled { "camera active" } else { "camera muted" }, disabled: busy() || !current.recording, onclick: move |_| toggle_camera(status, busy), if current.camera_enabled { Camera { size: 17, stroke_width: 2 } } else { CameraOff { size: 17, stroke_width: 2 } } }
                    MenuChevron { label: "Camera background", active: menu_open.read().as_str() == "camera", disabled: busy() || !current.recording, onclick: move |event: MouseEvent| toggle_menu(menu_open, "camera", event.data().client_coordinates().x) }
                }
                IconControl { label: if current.annotation_active { "Finish drawing" } else { "Draw on screen" }, class: if current.annotation_active { "annotate active" } else if current.annotations_visible { "annotate visible" } else { "annotate" }, disabled: busy() || !current.recording, onclick: move |_| run_simple("toggle_annotation_mode", busy), Pencil { size: 17, stroke_width: 2 } }
                IconControl { label: if current.smart_zoom_enabled { "Smart Zoom on — turn off for this part" } else { "Smart Zoom off — turn on for this part" }, class: if current.smart_zoom_enabled { "smart-zoom active" } else { "smart-zoom" }, pressed: Some(current.smart_zoom_enabled), disabled: busy() || !current.recording, onclick: move |_| toggle_smart_zoom(status,busy,zoom_error), ScanSearch { size:17,stroke_width:2 } }
                IconControl { label: if current.paused { "Resume recording" } else { "Pause recording" }, class: "pause", disabled: busy() || !current.recording, onclick: move |_| toggle_pause(status, busy), if current.paused { Play { size: 17, stroke_width: 2 } } else { Pause { size: 17, stroke_width: 2 } } }
                IconControl { label: "Stop and save recording", class: "stop", disabled: busy() || !current.recording, onclick: move |_| run_simple("stop_recording", busy), Square { size: 16, stroke_width: 2 } }
                IconControl { label: "Delete recording", class: "delete", disabled: busy() || !current.recording, onclick: move |_| show_delete_confirmation(), Trash { size: 17, stroke_width: 2 } }
            }
            if !zoom_error.read().is_empty() { div {class:"floating-control-error",role:"alert","{zoom_error}"} }
        }
    }
}

pub(super) fn RecordingDeleteConfirmation() -> Element {
    rsx! {
        Stylesheets {}
        div { class: "floating-delete-confirmation-shell",
            onpointerenter: move |_| async move { set_cursor_suppressed(true).await; },
            onpointerleave: move |_| async move { set_cursor_suppressed(false).await; },
            div { id: "recording-delete-confirmation", class: "floating-delete-confirmation", role: "alertdialog", aria_modal: "true", aria_label: "Delete recording confirmation",
                span { "Delete this recording?" }
                div { class: "floating-delete-actions",
                    button { class: "floating-delete-cancel", onclick: move |_| close_delete_confirmation(false), "Cancel" }
                    button { class: "floating-delete-confirm", onclick: move |_| close_delete_confirmation(true), "Confirm" }
                }
            }
        }
    }
}

pub(super) fn CameraControlsMenu() -> Element {
    let status = use_signal(StatusInfo::default);
    let mut devices = use_signal(Vec::<CameraDevice>::new);
    let busy = use_signal(|| false);
    let mut selected_color = use_signal(|| String::from("#4d4291"));
    let color_revision = use_signal(|| 0u64);
    use_future(move || poll_recording_status(status));
    use_future(fit_recording_menu_to_content);
    use_future(move || async move {
        let raw = invoke("list_cameras", JsValue::UNDEFINED).await;
        if let Ok(cameras) = serde_wasm_bindgen::from_value::<Vec<CameraDevice>>(raw) {
            devices.set(cameras);
        }
    });
    use_effect(move || {
        let _device_count = devices.read().len();
        spawn(fit_recording_menu_to_content());
    });
    use_effect(move || {
        let current = status.read();
        let _layout_state = (
            current.camera_background.clone(),
            current.camera_mirror,
        );
        drop(current);
        spawn(fit_recording_menu_to_content());
    });
    use_effect(move || {
        let color = status.read().camera_background_color.clone();
        if color_revision() == 0 && !color.is_empty() && color != selected_color() {
            selected_color.set(color);
        }
    });
    let current = status.read().clone();
    rsx! {
        Stylesheets {}
        div { class: "floating-recording-menu-shell",
            div { class: "floating-recording-menu dropdown-menu floating-camera-menu",
                span { class: "dropdown-title", "Camera source" }
                div { class: "floating-source-list",
                    ToolbarMenuOption {
                        label: "System default", selected: current.camera_device.is_empty(),
                        disabled: busy() || !current.recording,
                        onclick: move |_| set_camera_source(None, busy),
                    }
                    for device in devices.read().iter() {
                        ToolbarMenuOption {
                            label: device.name.clone(), selected: current.camera_device.eq_ignore_ascii_case(&device.id),
                            disabled: busy() || !current.recording,
                            onclick: {
                                let id = device.id.clone();
                                move |_| set_camera_source(Some(id.clone()), busy)
                            },
                        }
                    }
                }
                span { class: "dropdown-title floating-menu-section-title", "Camera background" }
                div { class: "floating-source-list",
                    for (kind, label) in [("blur", "Blur"), ("color", "Color"), ("image", "Image")] {
                        ToolbarMenuOption {
                            label, selected: current.camera_background == kind,
                            disabled: busy() || !current.recording,
                            onclick: {
                                let selected = current.camera_background.clone();
                                let color = selected_color();
                                move |_| set_camera_background_runtime(kind, selected.clone(), color.clone(), busy)
                            },
                        }
                    }
                }
                if current.camera_background == "color" {
                    label { class: "floating-camera-color",
                        span { "Background color" }
                        input {
                            r#type: "color",
                            aria_label: "Camera background color",
                            value: "{selected_color}",
                            disabled: !current.recording,
                            oninput: move |event| set_camera_color_runtime(event.value(), selected_color, color_revision)
                        }
                    }
                }
                span { class: "dropdown-title floating-menu-section-title", "Camera orientation" }
                ToolbarMenuOption {
                    label: "Mirror camera", selected: current.camera_mirror,
                    disabled: busy() || !current.recording,
                    onclick: move |_| set_camera_mirror_runtime(!current.camera_mirror, busy),
                }
            }
        }
    }
}

pub(super) fn MicrophoneControlsMenu() -> Element {
    let status = use_signal(StatusInfo::default);
    let devices = use_signal(Vec::<AudioDevice>::new);
    let outputs = use_signal(Vec::<AudioDevice>::new);
    let _refresh=audio_device_refresh::use_audio_device_refresh(devices,outputs);
    let busy = use_signal(|| false);
    use_future(move || poll_recording_status(status));
    use_effect(move || {
        let _devices = devices.read().clone();
        spawn(fit_recording_menu_to_content());
    });
    let current = status.read().clone();
    rsx! {
        Stylesheets {}
        div { class: "floating-recording-menu-shell",
            div { class: "floating-recording-menu dropdown-menu",
                span { class: "dropdown-title", "Microphone source" }
                div { class: "floating-source-list",
                    ToolbarMenuOption { label: "System default", selected: current.mic_device.is_empty(), disabled: busy() || !current.recording, onclick: move |_| set_microphone_source(None, busy) }
                    for device in devices.read().iter() {
                        ToolbarMenuOption { label: device.name.clone(), selected: current.mic_device == device.id, disabled: busy() || !current.recording, onclick: { let id = device.id.clone(); move |_| set_microphone_source(Some(id.clone()), busy) } }
                    }
                }
            }
        }
    }
}

async fn fit_recording_menu_to_content() {
    next_animation_frame().await;
    next_animation_frame().await;
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(Some(menu)) = document.query_selector(".floating-recording-menu") else {
        return;
    };
    let height = menu.get_bounding_client_rect().height().ceil();
    let Ok(args) = serde_wasm_bindgen::to_value(&RecordingMenuSizeArgs { height }) else {
        return;
    };
    let _ = invoke("resize_recording_controls_menu", args).await;
}

async fn poll_recording_status(mut status: Signal<StatusInfo>) {
    super::overlays::set_transparent_document_background();
    loop {
        if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(
            invoke("get_status", JsValue::UNDEFINED).await,
        ) {
            status.set(info);
        }
        sleep_ms(80).await;
    }
}

#[component]
fn IconControl(
    label: String,
    class: String,
    disabled: bool,
    #[props(default)] pressed: Option<bool>,
    onclick: EventHandler<MouseEvent>,
    children: Element,
) -> Element {
    rsx! { button { class: "floating-control-button icon {class}", title: "{label}", aria_label: "{label}", aria_pressed:pressed.map(|value|value.to_string()), disabled, onclick: move |event| onclick.call(event), {children} } }
}

#[component]
fn ToolbarMenuOption(label: String, selected: bool, disabled: bool, onclick: EventHandler<MouseEvent>) -> Element {
    rsx! {
        button { class: "dropdown-option", title: "{label}", r#type: "button", aria_pressed: selected,
            disabled, onclick: move |event| onclick.call(event),
            span { "{label}" }
            DropdownCheck { selected }
        }
    }
}

#[component]
fn MenuChevron(
    label: String,
    active: bool,
    disabled: bool,
    onclick: EventHandler<MouseEvent>,
) -> Element {
    rsx! { button { class: if active { "floating-menu-chevron active" } else { "floating-menu-chevron" }, title: "{label}", aria_label: "{label}", aria_expanded: active, r#type: "button", disabled, onclick: move |event: MouseEvent| { event.stop_propagation(); onclick.call(event); }, ChevronUp { size: 13, stroke_width: 2 } } }
}

async fn close_toolbar_menu(mut menu_open: Signal<String>) {
    if menu_open.read().is_empty() { return; }
    menu_open.set(String::new());
    let args = serde_wasm_bindgen::to_value(&RecordingMenuArgs { menu: None, anchor_x: None }).unwrap();
    let _ = invoke("set_recording_controls_menu", args).await;
}

async fn run_simple(command: &'static str, mut busy: Signal<bool>) {
    if busy() {
        return;
    }
    busy.set(true);
    let _ = invoke(command, JsValue::UNDEFINED).await;
    busy.set(false);
}

async fn toggle_pause(status: Signal<StatusInfo>, busy: Signal<bool>) {
    run_simple(
        if status.read().paused {
            "resume_recording"
        } else {
            "pause_recording"
        },
        busy,
    )
    .await;
}

async fn toggle_smart_zoom(mut status: Signal<StatusInfo>,mut busy: Signal<bool>,mut error:Signal<String>) {
    if busy() {return;}
    busy.set(true);
    error.set(String::new());
    let enabled=!status.peek().smart_zoom_enabled;
    let args=serde_wasm_bindgen::to_value(&RecordingToggleArgs {enabled}).unwrap();
    let response=invoke("set_recording_smart_zoom_enabled",args).await;
    if let Ok(result)=serde_wasm_bindgen::from_value::<Ack>(response) {
        if result.ok {status.write().smart_zoom_enabled=enabled;}
        else {error.set(result.error.unwrap_or_else(||"Could not change Smart Zoom. Try again.".into()));}
    } else {error.set("Could not change Smart Zoom. Try again.".into());}
    busy.set(false);
}

fn show_delete_confirmation() {
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&DeleteConfirmationArgs { open: true }).unwrap();
        let _ = invoke("set_recording_delete_confirmation", args).await;
    });
}

fn close_delete_confirmation(delete: bool) {
    spawn(async move {
        if let Some(element) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("recording-delete-confirmation"))
        {
            let _ = element.set_attribute("class", "floating-delete-confirmation");
        }
        sleep_ms(160).await;
        set_cursor_suppressed(false).await;
        if delete {
            let _ = invoke("delete_recording", JsValue::UNDEFINED).await;
        } else {
            let args = serde_wasm_bindgen::to_value(&DeleteConfirmationArgs { open: false })
                .unwrap();
            let _ = invoke("set_recording_delete_confirmation", args).await;
        }
    });
}

async fn toggle_audio(command: &'static str, muted: bool, mut busy: Signal<bool>) {
    if busy() {
        return;
    }
    busy.set(true);
    let args = serde_wasm_bindgen::to_value(&RecordingMicMuteArgs { muted }).unwrap();
    let _ = invoke(command, args).await;
    busy.set(false);
}

fn toggle_microphone(status: Signal<StatusInfo>, busy: Signal<bool>) {
    spawn(async move {
        let current = status.read().clone();
        if current.mic_enabled {
            toggle_audio("set_recording_microphone_muted", !current.mic_muted, busy).await;
        } else {
            let mut busy = busy;
            if busy() {
                return;
            }
            busy.set(true);
            let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs { enabled: true }).unwrap();
            let _ = invoke("set_recording_microphone_enabled", args).await;
            busy.set(false);
        }
    });
}

async fn toggle_camera(status: Signal<StatusInfo>, mut busy: Signal<bool>) {
    if busy() {
        return;
    }
    busy.set(true);
    let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs {
        enabled: !status.read().camera_enabled,
    })
    .unwrap();
    let _ = invoke("set_recording_camera_enabled", args).await;
    busy.set(false);
}

fn set_camera_source(device: Option<String>, busy: Signal<bool>) {
    spawn(async move {
        let mut busy = busy;
        if busy() {
            return;
        }
        busy.set(true);
        let args = serde_wasm_bindgen::to_value(&DeviceArgs { device }).unwrap();
        let _ = invoke("set_recording_camera_device", args).await;
        busy.set(false);
    });
}

async fn set_camera_background_runtime(
    kind: &'static str,
    selected: String,
    color: String,
    mut busy: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    let next = if selected == kind { "none" } else { kind };
    if next == "image" {
        let _ = invoke("choose_camera_background", JsValue::UNDEFINED).await;
    } else {
        let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
            kind: String::from(next),
            path: None,
            color: (next == "color").then_some(color),
        })
        .unwrap();
        let _ = invoke("set_camera_background", args).await;
    }
    busy.set(false);
}

fn set_camera_mirror_runtime(enabled: bool, busy: Signal<bool>) {
    spawn(async move {
        let mut busy = busy;
        if busy() {
            return;
        }
        busy.set(true);
        let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs { enabled }).unwrap();
        let _ = invoke("set_camera_mirror", args).await;
        busy.set(false);
    });
}

fn set_camera_color_runtime(
    value: String,
    mut selected_color: Signal<String>,
    mut revision: Signal<u64>,
) {
    selected_color.set(value.clone());
    let request = revision().wrapping_add(1);
    revision.set(request);
    spawn(async move {
        sleep_ms(100).await;
        if revision() != request {
            return;
        }
        let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
            kind: String::from("color"),
            path: None,
            color: Some(value),
        })
        .unwrap();
        let _ = invoke("set_camera_background", args).await;
        if revision() == request {
            revision.set(0);
        }
    });
}

async fn set_microphone_source(device: Option<String>, mut busy: Signal<bool>) {
    if busy() {
        return;
    }
    busy.set(true);
    let args = serde_wasm_bindgen::to_value(&DeviceArgs { device }).unwrap();
    let _ = invoke("set_recording_microphone_device", args).await;
    busy.set(false);
}

async fn toggle_menu(mut menu_open: Signal<String>, requested: &'static str, anchor_x: f64) {
    let next = (menu_open.read().as_str() != requested).then(|| String::from(requested));
    let args = serde_wasm_bindgen::to_value(&RecordingMenuArgs {
        anchor_x: next.as_ref().map(|_| anchor_x),
        menu: next.clone(),
    })
    .unwrap();
    if serde_wasm_bindgen::from_value::<Ack>(invoke("set_recording_controls_menu", args).await)
        .map(|response| response.ok)
        .unwrap_or(false)
    {
        menu_open.set(next.unwrap_or_default());
    }
}

async fn begin_controls_drag(mut menu_open: Signal<String>) {
    if !menu_open.read().is_empty() {
        let args = serde_wasm_bindgen::to_value(&RecordingMenuArgs {
            menu: None,
            anchor_x: None,
        })
        .unwrap();
        let _ = invoke("set_recording_controls_menu", args).await;
        menu_open.set(String::new());
    }
    let _ = invoke("start_recording_controls_drag", JsValue::UNDEFINED).await;
}
