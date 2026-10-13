use super::*;

#[component]
pub(super) fn CameraSettings(
    recording: bool,
    busy: Signal<bool>,
    cam_devices: Signal<Vec<CameraDevice>>,
    camera_sel: Signal<String>,
    camera_background: Signal<String>,
    camera_background_name: Signal<String>,
    camera_background_path: Signal<String>,
    camera_background_color: Signal<String>,
    camera_background_busy: Signal<bool>,
    corner: Signal<String>,
    show_corner: bool,
    error: Signal<String>,
) -> Element {
    let camera_sel = camera_sel;
    let mut corner = corner;
    let mut color_revision = use_signal(|| 0u64);
    let license = pro_ui();

    let set_background = move |kind: &'static str| {
        to_owned![camera_background, camera_background_color, camera_background_busy, error];
        async move {
            if kind != "none" && !license.access().advanced_camera { request_pro("Camera backgrounds require Pro. Camera recording, basic size and position remain Free."); return; }
            camera_background_busy.set(true);
            let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
                kind: kind.to_owned(),
                path: None,
                color: (kind == "color").then(|| camera_background_color.read().clone()),
            })
            .unwrap();
            match serde_wasm_bindgen::from_value::<StringResp>(
                invoke("set_camera_background", args).await,
            ) {
                Ok(response) if response.ok => camera_background.set(kind.to_owned()),
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("could not change camera background")),
                ),
                Err(_) => error.set(String::from("unexpected camera background response")),
            }
            camera_background_busy.set(false);
        }
    };

    let mut set_color = move |value: String| {
        if !license.access().advanced_camera { request_pro("Custom camera backgrounds require Pro."); return; }
        to_owned![camera_background, camera_background_color, camera_background_busy, error];
        camera_background_color.set(value.clone());
        camera_background.set(String::from("color"));
        let revision = color_revision().wrapping_add(1);
        color_revision.set(revision);
        spawn(async move {
            sleep_ms(100).await;
            if color_revision() != revision {
                return;
            }
            camera_background_busy.set(true);
            let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
                kind: String::from("color"),
                path: None,
                color: Some(value.clone()),
            })
            .unwrap();
            match serde_wasm_bindgen::from_value::<StringResp>(
                invoke("set_camera_background", args).await,
            ) {
                Ok(response) if response.ok => error.set(String::new()),
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("could not change camera color")),
                ),
                Err(_) => error.set(String::from("unexpected camera color response")),
            }
            camera_background_busy.set(false);
        });
    };

    let choose_background = move |_| {
        to_owned![
            camera_background,
            camera_background_name,
            camera_background_path,
            camera_background_busy,
            error
        ];
        async move {
            if !license.access().advanced_camera { request_pro("Custom camera backgrounds require Pro."); return; }
            camera_background_busy.set(true);
            match serde_wasm_bindgen::from_value::<BackgroundChoiceResp>(
                invoke("choose_camera_background", JsValue::UNDEFINED).await,
            ) {
                Ok(BackgroundChoiceResp {
                    ok: true,
                    data: Some(choice),
                    ..
                }) if !choice.path.is_empty() => {
                    camera_background.set(String::from("image"));
                    camera_background_name.set(choice.name);
                    camera_background_path.set(choice.path);
                }
                Ok(BackgroundChoiceResp { ok: true, .. }) => {}
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("could not load camera background")),
                ),
                Err(_) => error.set(String::from("unexpected camera background response")),
            }
            camera_background_busy.set(false);
        }
    };

    rsx! {
        section {
            class: "settings-panel",
            div {
                class: "panel-heading",
                h3 { "Camera" }
                p { if show_corner { "Default source, background, and placement" } else { "Source and background for the next session" } }
            }
         div {
            class: "format-row",
            span { class: "format-label", "Camera" }
            SettingsSelect {
                aria_label: "Camera source",
                options: camera_device_options(&cam_devices.read()),
                selected: camera_sel,
                disabled: busy() || recording
            }
        }
         div {
            class: "format-row",
            div {
                class: "setting-copy",
                span { class: "format-label", "Camera background" }
                if camera_background.read().as_str() == "image" && !camera_background_name.read().is_empty() {
                    span { class: "setting-note", title: "{camera_background_name}", "{camera_background_name}" }
                } else {
                    span { class: "setting-note", "Pro · AI person cutout" }
                }
            }
            div {
                class: "camera-background-controls",
                div { class: "segmented camera-background-options",
                  button {
                    class: if camera_background.read().as_str() == "none" { "seg active" } else { "seg" },
                    disabled: busy() || recording || camera_background_busy(),
                    onclick: move |_| set_background("none"),
                    "Off"
                }
                button {
                    class: if camera_background.read().as_str() == "blur" { "seg active" } else { "seg" },
                    disabled: busy() || recording || camera_background_busy(),
                    onclick: move |_| set_background("blur"),
                    "Blur"
                }
                button {
                    class: if camera_background.read().as_str() == "color" { "seg active" } else { "seg" },
                    disabled: busy() || recording || camera_background_busy(),
                    onclick: move |_| set_background("color"),
                    "Color"
                }
                button {
                    class: if camera_background.read().as_str() == "image" { "seg active" } else { "seg" },
                    disabled: busy() || recording || camera_background_busy(),
                    onclick: choose_background,
                    "Custom image"
                  }
                }
                if camera_background.read().as_str() == "color" {
                    label {
                        class: "camera-color-picker",
                        span { "Background color" }
                        input {
                            r#type: "color",
                            aria_label: "Camera background color",
                            value: "{camera_background_color}",
                            disabled: busy() || recording,
                            oninput: move |event| set_color(event.value())
                        }
                    }
                }
            }
        }
         if show_corner {
            div {
                class: "format-row",
                span { class: "format-label", "Camera corner" }
                div {
                    class: "segmented",
                    button { class: if corner.read().as_str() == "auto" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| corner.set(String::from("auto")), "Auto" }
                    button { class: if corner.read().as_str() == "tl" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| corner.set(String::from("tl")), "TL" }
                    button { class: if corner.read().as_str() == "tr" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| corner.set(String::from("tr")), "TR" }
                    button { class: if corner.read().as_str() == "bl" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| corner.set(String::from("bl")), "BL" }
                    button { class: if corner.read().as_str() == "br" { "seg active" } else { "seg" }, disabled: busy() || recording, onclick: move |_| corner.set(String::from("br")), "BR" }
                }
            }
         }
         }


    }
}

fn camera_device_options(devices: &[CameraDevice]) -> Vec<(String, String)> {
    let mut options = vec![
        (String::new(), String::from("Off")),
        (String::from("__default__"), String::from("System default")),
    ];
    options.extend(
        devices
            .iter()
            .map(|device| (device.id.clone(), device.name.clone())),
    );
    options
}
