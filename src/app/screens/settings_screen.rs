use super::preferences::{PreferenceSignals, persist_preferences};
use super::*;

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
    let saved = use_signal(String::new);
    let theme = preferences.theme;
    let mut countdown = preferences.countdown_seconds;
    let notifications = preferences.notifications;
    let minimize = preferences.minimize;
    let camera_shape = preferences.camera_shape;
    let camera_size = preferences.camera_size_index;
    use_effect(move || apply_theme_preference(&theme.read(), true));

    rsx! {
        main { class: "settings-page",
            header { class: "settings-screen-header",
                div { class: "settings-back-area",
                    button {
                        class: "app-back-button",
                        aria_label: "Back to recorder",
                        title: "Back to recorder",
                        onclick: move |_| async move {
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
                    h1 { "Settings" }
                }
                div { class: "settings-save-area",
                    if !saved.read().is_empty() {
                        span { class: "settings-saved", "{saved}" }
                    }
                    button {
                        disabled: busy() || recording,
                        onclick: move |_| persist_preferences(preferences, saved, error),
                        "Save settings"
                    }
                }
            }
            div { class: "settings-page-content",
              section { class: "settings-panel",
                div { class: "panel-heading", h3 { "Appearance" } p { "Choose how Kelios looks across its windows" } }
                ChoiceRow { label: "Theme", values: vec![("system", "System"), ("light", "Light"), ("dark", "Dark")], selected: preferences.theme, disabled: busy() || recording }
              }
              section { class: "settings-panel",
                div { class: "panel-heading", h3 { "Recording defaults" } p { "Output and monitoring defaults for new sessions" } }
                ChoiceRow { label: "Output format", values: vec![("mp4", "MP4"), ("mkv", "MKV")], selected: preferences.format, disabled: busy() || recording }
                ChoiceRow { label: "Frame rate", values: vec![("auto", "Auto"), ("24", "24"), ("30", "30"), ("60", "60")], selected: preferences.fps, disabled: busy() || recording }
                ToggleRow { label: "Save separate media tracks", note: "Recommended for editing screen, camera, and audio independently.", value: preferences.separate_media, disabled: busy() || recording }
                ToggleRow { label: "Live recording preview", note: "Show a draggable view of the exact recorded output.", value: preferences.live_preview, disabled: busy() || recording }
                div { class: "format-row",
                    div { class: "setting-copy", span { class: "format-label", "Countdown" } span { class: "setting-note", "Delay before recording begins" } }
                    div { class: "segmented",
                        for value in [0u64, 3, 5, 10] {
                            button { class: if countdown() == value { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| countdown.set(value), if value == 0 { "Off" } else { "{value}s" } }
                        }
                    }
                }
            }
            AudioSettings { recording, busy, mic: preferences.mic, mic_devices, mic_device: preferences.mic_device, mic_level, mic_gain: preferences.mic_gain, voice_processing: preferences.voice_processing, system: preferences.system, sys_devices: system_devices, system_device: preferences.system_device, system_level, system_gain: preferences.system_gain }
            CameraSettings { recording, busy, cam_devices: camera_devices, camera_sel: preferences.camera, camera_background: preferences.camera_background, camera_background_name: preferences.camera_background_name, camera_background_path: preferences.camera_background_path, camera_background_busy, corner: preferences.camera_corner, show_corner: true, error }
            section { class: "settings-panel",
                div { class: "panel-heading", h3 { "Camera appearance" } p { "Default shape and size; drag the preview to set its position" } }
                div { class: "format-row", span { class: "format-label", "Shape" }
                    div { class: "segmented",
                        button { class: if camera_shape() == "circle" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(String::from("circle"), camera_size(), camera_shape, camera_size, error), "Circle" }
                        button { class: if camera_shape() == "rectangle" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(String::from("rectangle"), camera_size(), camera_shape, camera_size, error), "Rectangle" }
                        button { class: if camera_shape() == "portrait" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(String::from("portrait"), camera_size(), camera_shape, camera_size, error), "Portrait" }
                    }
                }
                div { class: "format-row", span { class: "format-label", "Size" }
                    div { class: "segmented",
                        for (index, label) in ["Small", "Medium", "Large"].into_iter().enumerate() {
                            button { class: if camera_size() == index { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| update_camera_appearance(camera_shape(), index, camera_shape, camera_size, error), "{label}" }
                        }
                    }
                }
            }
            section { class: "settings-panel",
                div { class: "panel-heading", h3 { "App behavior" } p { "Recording notifications and window behavior" } }
                ToggleRow { label: "Recording-complete notification", note: "Show a native system notification after saving.", value: notifications, disabled: busy() || recording }
                ToggleRow { label: "Minimize while recording", note: "Hide the main Kelios window and taskbar entry during capture.", value: minimize, disabled: busy() || recording }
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
    let args = serde_wasm_bindgen::to_value(&BubbleAppearanceArgs {
        shape,
        size_index,
    })
    .unwrap();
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
