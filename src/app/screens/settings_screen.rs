use super::preferences::{PreferenceSignals, flush_preferences};
use super::*;

static SETTINGS_CURSOR_PREVIEWS: [(&str, Asset); 5] = [
    ("Arrow", asset!("/assets/cursors/mouse-pointer-2.svg")),
    ("Hand", asset!("/assets/cursors/pointer.svg")),
    ("Grab", asset!("/assets/cursors/hand-grab.svg")),
    ("Text", asset!("/assets/cursors/text-cursor.svg")),
    ("Draw", asset!("/assets/cursors/pencil.svg")),
];

#[component]
pub(super) fn SettingsScreen(
    workspace: Signal<String>,
    error: Signal<String>,
    busy: Signal<bool>,
    recording: bool,
    preferences: PreferenceSignals,
    mic_devices: Signal<Vec<AudioDevice>>,
    system_devices: Signal<Vec<AudioDevice>>,
    camera_devices: Signal<Vec<CameraDevice>>,
    camera_background_busy: Signal<bool>,
    mic_level: Signal<f32>,
    system_level: Signal<f32>,
) -> Element {
    let mut workspace = workspace;
    let mut settings_section = use_signal(String::new);
    let license = pro_ui();
    let section_title = match settings_section.read().as_str() {
        "general" => "General",
        "recording" => "Recording",
        "audio" => "Audio",
        "camera" => "Camera",
        "cursor" => "Cursor",
        "zoom" => "Smart Zoom",
        "license" => "License",
        "feedback" => "Feedback",
        _ => "Settings",
    };
    use_effect(move || {
        let _selected = settings_section();
        if let Some(content) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("settings-category-content"))
        {
            content.set_scroll_top(0);
        }
        if let Some(title) = web_sys::window()
            .and_then(|w| w.document())
            .and_then(|d| d.get_element_by_id("settings-screen-title"))
        {
            use wasm_bindgen::JsCast;
            if let Ok(title) = title.dyn_into::<web_sys::HtmlElement>() {
                let _ = title.focus();
            }
        }
    });
    let theme = preferences.theme;
    let mut countdown = preferences.countdown_seconds;
    let notifications = preferences.notifications;
    let minimize = preferences.minimize;
    let camera_shape = preferences.camera_shape;
    let camera_size = preferences.camera_size_index;
    let mut separate_media = preferences.separate_media;
    let auto_zoom = preferences.auto_zoom_enabled;
    let mut cursor_size = preferences.cursor_size_percent;
    use_effect(move || apply_theme_preference(&theme.read(), true));
    use_effect(move || {
        if auto_zoom() && !separate_media() {
            separate_media.set(true);
        }
    });
    let set_camera_mirror = move |enabled: bool| {
        let mut camera_mirror = preferences.camera_mirror;
        let mut error = error;
        async move {
            let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs { enabled }).unwrap();
            match serde_wasm_bindgen::from_value::<Ack>(invoke("set_camera_mirror", args).await) {
                Ok(response) if response.ok => {
                    camera_mirror.set(enabled);
                    error.set(String::new());
                }
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not change camera mirroring.")),
                ),
                Err(_) => error.set(String::from("Unexpected camera mirror response.")),
            }
        }
    };

    rsx! {
        main { class: "settings-page",
            header { class: "settings-screen-header",
                div { class: "settings-back-area",
                    button {
                        class: "app-back-button",
                        aria_label: if settings_section.read().is_empty() { "Back to recorder" } else { "Back to settings" },
                        title: if settings_section.read().is_empty() { "Back to recorder" } else { "Back to settings" },
                        disabled: busy() || camera_background_busy(),
                        onclick: move |_| async move {
                            if !settings_section.read().is_empty() {
                                settings_section.set(String::new());
                                return;
                            }
                            if !flush_preferences(preferences).await { return; }
                            let args = serde_wasm_bindgen::to_value(&WorkspaceArgs {
                                editor: false,
                                reduced_motion: prefers_reduced_motion(),
                            })
                            .unwrap();
                            let raw = invoke("set_main_workspace", args).await;
                            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                                Ok(response) if response.ok => {
                                    error.set(String::new());
                                    workspace.set(String::from("recorder"));
                                }
                                Ok(response) => error.set(
                                    response.error.unwrap_or_else(|| {
                                        String::from("Could not return to the recorder.")
                                    }),
                                ),
                                Err(_) => error.set(String::from("Unexpected workspace response.")),
                            }
                        },
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                    h1 { id: "settings-screen-title", tabindex: "-1", "{section_title}" }
                }
                div { class: "settings-save-area",
                    if !matches!(settings_section.read().as_str(), "feedback" | "license") && !preferences.autosave_status.read().is_empty() {
                        span { class: if preferences.autosave_status.read().as_str() == "error" { "settings-autosave-error" } else { "settings-saved" }, role: "status",
                            title: preferences.autosave_error.read().clone(),
                            {match preferences.autosave_status.read().as_str() {
                                "saving" => "Saving…", "error" => "Couldn't save settings", _ => "Saved",
                            }}
                        }
                    }
                }
            }
            div { class: "settings-page-content", id: "settings-category-content",
              if settings_section.read().is_empty() {
                nav { class: "settings-menu", aria_label: "Settings sections",
                  for (value, label) in [("general","General"),("recording","Recording"),("audio","Audio"),("camera","Camera"),
                    ("cursor","Cursor"),("zoom","Smart Zoom"),("license","License"),("feedback","Feedback")] {
                    button { class: "settings-menu-button", r#type: "button",
                      aria_label: format!("Open {label} settings"), aria_controls: format!("settings-category-{value}"),
                      onclick: move |_| settings_section.set(value.to_string()),
                      span { "{label}" }
                      lucide_dioxus::ChevronRight { size: 17, stroke_width: 2 }
                    }
                  }
                }
              }
              div { class: "settings-category", id: "settings-category-general", hidden: settings_section.read().as_str() != "general",
                section { class: "settings-panel",
                div { class: "panel-heading", h3 { "Appearance" } p { "Choose how Kelios looks across its windows" } }
                ChoiceRow { label: "Theme", values: vec![("system", "System"), ("light", "Light"), ("dark", "Dark")], selected: preferences.theme, disabled: busy() || recording }
              }
                section { class: "settings-panel",
                div { class: "panel-heading", h3 { "App behavior" } p { "Recording notifications and window behavior" } }
                ToggleRow { label: "Recording-complete notification", note: "Show a native system notification after saving.", value: notifications, disabled: busy() || recording }
                ToggleRow { label: "Minimize while recording", note: "Hide the main Kelios window and taskbar entry during capture.", value: minimize, disabled: busy() || recording }
            }
              }
              div { class: "settings-category", id: "settings-category-recording", hidden: settings_section.read().as_str() != "recording",
                section { class: "settings-panel",
                  div { class: "panel-heading", h3 { "Recording" } p { "Defaults for new recordings" } }
                  div { class: "format-row",
                    div { class: "setting-copy", span { class: "format-label", "Countdown" } span { class: "setting-note", "Delay before recording begins" } }
                    div { class: "segmented",
                        for value in [0u64, 3, 5, 10] {
                            button { class: if countdown() == value { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| countdown.set(value), if value == 0 { "Off" } else { "{value}s" } }
                        }
                    }
                }
                  ToggleRow { label: "Live recording preview", note: "Show a draggable view of the exact recorded output.", value: preferences.live_preview, disabled: busy() || recording }
                }
                details { class: "settings-panel settings-advanced",
                  summary { "Advanced" }
                  ChoiceRow { label: "Output format", values: vec![("mp4", "MP4"), ("mkv", "MKV")], selected: preferences.format, disabled: busy() || recording }
                ChoiceRow { label: "Frame rate", values: vec![("auto", "Auto"), ("24", "24"), ("30", "30"), ("60", "60")], selected: preferences.fps, disabled: busy() || recording }
                ToggleRow { label: "Save separate media tracks", note: if *preferences.auto_zoom_enabled.read() { "Required while Smart Zoom is enabled." } else { "Recommended for editing screen, camera, and audio independently." }, value: preferences.separate_media, disabled: busy() || recording || *preferences.auto_zoom_enabled.read() }
                }
              }
              div { class: "settings-category", id: "settings-category-audio", hidden: settings_section.read().as_str() != "audio",
                AudioSettings { active: settings_section.read().as_str() == "audio", recording, busy, mic: preferences.mic, mic_devices, mic_device: preferences.mic_device, mic_level, mic_gain: preferences.mic_gain, voice_processing: preferences.voice_processing, noise_suppression: preferences.noise_suppression, system: preferences.system, sys_devices: system_devices, system_device: preferences.system_device, system_level, system_gain: preferences.system_gain }
              }
              div { class: "settings-category", id: "settings-category-camera", hidden: settings_section.read().as_str() != "camera",
                CameraSettings { recording, busy, cam_devices: camera_devices, camera_sel: preferences.camera, camera_background: preferences.camera_background, camera_background_name: preferences.camera_background_name, camera_background_path: preferences.camera_background_path, camera_background_color: preferences.camera_background_color, camera_background_busy, corner: preferences.camera_corner, show_corner: true, error }
            section { class: "settings-panel",
                div { class: "panel-heading", h3 { "Camera appearance" } p { "Default shape and size; drag the preview to set its position" } }
                div { class: "format-row", span { class: "format-label", "Shape" }
                    div { class: "segmented",
                        button { class: if camera_shape() == "circle" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(String::from("circle"), camera_size(), camera_shape, camera_size, error), "Circle" }
                        button { class: if camera_shape() == "rectangle" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| { if license.access().advanced_camera { spawn(update_camera_appearance(String::from("rectangle"), camera_size(), camera_shape, camera_size, error)); } else { request_pro("Custom camera shapes require Pro. Circle, basic size and position remain Free."); } }, "Rectangle · Pro" }
                        button { class: if camera_shape() == "portrait" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| { if license.access().advanced_camera { spawn(update_camera_appearance(String::from("portrait"), camera_size(), camera_shape, camera_size, error)); } else { request_pro("Portrait camera styling requires Pro."); } }, "Portrait · Pro" }
                    }
                }
                div { class: "format-row", span { class: "format-label", "Size" }
                    div { class: "segmented",
                        for (index, label) in ["Small", "Medium", "Large"].into_iter().enumerate() {
                            button { class: if camera_size() == index { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(camera_shape(), index, camera_shape, camera_size, error), "{label}" }
                        }
                    }
                }
                div { class: "format-row",
                    div { class: "setting-copy",
                        span { class: "format-label", "Mirror camera" }
                        span { class: "setting-note", "Flip the preview and recorded camera track horizontally" }
                    }
                    div { class: "segmented",
                        button { class: if (preferences.camera_mirror)() { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| set_camera_mirror(true), "On" }
                        button { class: if !(preferences.camera_mirror)() { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| set_camera_mirror(false), "Off" }
                    }
                }
            }
              }
              div { class: "settings-category", id: "settings-category-cursor", hidden: settings_section.read().as_str() != "cursor",
                section { class: "settings-panel",
                  div { class: "panel-heading", h3 { "Cursor" } p { "Size and preview for new recordings" } }
                  div { class: "format-row cursor-size-setting",
                    div { class: "setting-copy",
                        span { class: "format-label", "Cursor size" }
                        span { class: "setting-note", "Custom size · Pro" }
                    }
                    div { class: "volume-control",
                        SettingsSlider {
                            class: "volume-slider", aria_label: "Cursor size",
                            aria_value_text: format!("{} percent", cursor_size()),
                            min: f64::from(kelios_project::MIN_CURSOR_SIZE_PERCENT),
                            max: f64::from(kelios_project::MAX_CURSOR_SIZE_PERCENT),
                            step: 5.0, value: f64::from(cursor_size()),
                            disabled: busy() || recording,
                            oninput: move |value: f64| { if license.access().advanced_cursor || value.round() as u16 == 100 { cursor_size.set(value.round() as u16); } else { request_pro("Custom cursor size requires Pro. The default 100% cursor remains Free."); } },
                            oncommit: move |_value: f64| {},
                        }
                        output { class: "volume-value", "{cursor_size}%" }
                        if !license.access().advanced_cursor && cursor_size() != 100 {
                            button { class: "license-secondary", disabled: busy() || recording,
                                onclick: move |_| cursor_size.set(100), "Default" }
                        }
                    }
                    div { class: "cursor-size-preview", aria_label: "Cursor previews",
                        for (label, source) in SETTINGS_CURSOR_PREVIEWS.iter() {
                            figure { class: "cursor-size-preview-item", key: "{label}",
                                div { class: "cursor-size-preview-shape",
                                    img {
                                        src: *source, alt: format!("{label} cursor"), draggable: "false",
                                        style: format!("width: {0}px; height: {0}px;", 32.0 * kelios_project::cursor_size_scale(cursor_size())),
                                    }
                                }
                                figcaption { "{label}" }
                            }
                        }
                    }
                }
                }
              }
              div { class: "settings-category", id: "settings-category-zoom", hidden: settings_section.read().as_str() != "zoom",
                section { class: "settings-panel",
                  div { class: "panel-heading", h3 { "Smart Zoom" } p { "Automatically follow clicks and typing" } }
                  ToggleRow { label: "Smart Zoom", note: if license.access().smart_zoom { "Follow clicks and typing. Original media stays untouched." } else { "Free preview · Applying and exporting Smart Zoom requires Pro." }, value: preferences.auto_zoom_enabled, disabled: busy() || recording }
                if *preferences.auto_zoom_enabled.read() {
                    ChoiceRow { label: "Zoom intensity", values: vec![("subtle", "Subtle"), ("balanced", "Balanced"), ("close", "Close")], selected: preferences.auto_zoom_intensity, disabled: busy() || recording }
                    ChoiceRow { label: "Zoom motion", values: vec![("smooth", "Smooth"), ("responsive", "Responsive")], selected: preferences.auto_zoom_motion, disabled: busy() || recording }
                }
                }
              }
              div { class: "settings-category", id: "settings-category-license", hidden: settings_section.read().as_str() != "license",
                license_settings::LicenseSettings {}
              }
              div { class: "settings-category", id: "settings-category-feedback", hidden: settings_section.read().as_str() != "feedback",
                feedback_settings::FeedbackSettings {}
              }
              if !error.read().is_empty() { p { class: "error", "{error}" } }
            }
        }
    }
}

async fn update_camera_appearance(
    shape: String,
    size_index: usize,
    mut camera_shape: Signal<String>,
    mut camera_size: Signal<usize>,
    mut error: Signal<String>,
) {
    let args = serde_wasm_bindgen::to_value(&BubbleAppearanceArgs { shape, size_index }).unwrap();
    match serde_wasm_bindgen::from_value::<BubbleAppearanceResp>(
        invoke("set_camera_bubble_appearance", args).await,
    ) {
        Ok(response) if response.ok => {
            if let Some(appearance) = response.data {
                camera_shape.set(appearance.shape);
                camera_size.set(appearance.size_index);
            }
        }
        Ok(response) => error.set(
            response
                .error
                .unwrap_or_else(|| String::from("Could not update camera preview.")),
        ),
        Err(_) => error.set(String::from("Unexpected camera preview response.")),
    }
}

#[component]
fn ToggleRow(label: String, note: String, value: Signal<bool>, disabled: bool) -> Element {
    let mut value = value;
    rsx! { div { class: "format-row", div { class: "setting-copy", span { class: "format-label", "{label}" } span { class: "setting-note setting-note-wrap", "{note}" } } div { class: "segmented", button { class: if value() { "seg active" } else { "seg" }, disabled, onclick: move |_| value.set(true), "On" } button { class: if !value() { "seg active" } else { "seg" }, disabled, onclick: move |_| value.set(false), "Off" } } } }
}

#[component]
fn ChoiceRow(
    label: String,
    values: Vec<(&'static str, &'static str)>,
    selected: Signal<String>,
    disabled: bool,
) -> Element {
    let mut selected = selected;
    rsx! { div { class: "format-row", span { class: "format-label", "{label}" } div { class: "segmented", for (value, title) in values { button { class: if selected.read().as_str() == value { "seg active" } else { "seg" }, disabled, onclick: move |_| selected.set(String::from(value)), "{title}" } } } } }
}
