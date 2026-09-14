use super::*;

#[component]
pub(super) fn CameraSettings(
    recording: bool,
    busy: Signal<bool>,
    cam_devices: Signal<Vec<CameraDevice>>,
    camera_sel: Signal<String>,
    camera_background: Signal<String>,
    camera_background_name: Signal<String>,
    camera_background_busy: Signal<bool>,
    corner: Signal<String>,
    error: Signal<String>,
) -> Element {
    let mut camera_sel = camera_sel;
    let mut corner = corner;

    let set_background = move |kind: &'static str| {
        to_owned![camera_background, camera_background_busy, error];
        async move {
            camera_background_busy.set(true);
            let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
                kind: kind.to_owned(),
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

    let choose_background = move |_| {
        to_owned![
            camera_background,
            camera_background_name,
            camera_background_busy,
            error
        ];
        async move {
            camera_background_busy.set(true);
            match serde_wasm_bindgen::from_value::<StringResp>(
                invoke("choose_camera_background", JsValue::UNDEFINED).await,
            ) {
                Ok(StringResp {
                    ok: true,
                    data: Some(name),
                    ..
                }) if !name.is_empty() => {
                    camera_background.set(String::from("image"));
                    camera_background_name.set(name);
                }
                Ok(StringResp { ok: true, .. }) => {}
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
                p { "Preview source, background, and placement" }
            }
         div {
            class: "format-row",
            span { class: "format-label", "Camera" }
            div {
                class: "picker-wrap",
                select {
                    class: "picker",
                    disabled: busy() || recording,
                    onchange: move |e| camera_sel.set(e.value()),
                    option { value: "", selected: camera_sel.read().is_empty(), "Off" }
                    option {
                        value: "__default__",
                        selected: *camera_sel.read() == "__default__",
                        "System default"
                    }
                    for d in cam_devices.read().iter() {
                        option {
                            value: "{d.id}",
                            selected: *camera_sel.read() == d.id,
                            "{d.name}"
                        }
                    }
                }
                ChevronDown { class: "picker-chevron", size: 14, stroke_width: 2 }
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
                    span { class: "setting-note", "AI person cutout · no green screen" }
                }
            }
            div {
                class: "segmented camera-background-options",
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
                    "Image…"
                }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "Camera corner" }
            div {
                class: "segmented",
                button {
                    class: if corner.read().as_str() == "auto" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| corner.set(String::from("auto")),
                    "Auto"
                }
                button {
                    class: if corner.read().as_str() == "tl" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| corner.set(String::from("tl")),
                    "TL"
                }
                button {
                    class: if corner.read().as_str() == "tr" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| corner.set(String::from("tr")),
                    "TR"
                }
                button {
                    class: if corner.read().as_str() == "bl" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| corner.set(String::from("bl")),
                    "BL"
                }
                button {
                    class: if corner.read().as_str() == "br" { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| corner.set(String::from("br")),
                    "BR"
                }
            }
        }
         }


    }
}
