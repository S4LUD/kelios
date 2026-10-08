use super::*;

#[derive(Clone, Deserialize, PartialEq)]
struct DevControl {
    id: String,
    label: String,
    enabled: bool,
    group: String,
}

#[derive(Deserialize)]
struct DevSnapshot {
    available: bool,
    controls: Vec<DevControl>,
}

#[derive(Deserialize)]
struct DevResponse {
    ok: bool,
    data: Option<DevSnapshot>,
}

#[derive(Serialize)]
struct DevControlArgs {
    id: String,
    enabled: bool,
}

fn dev_access_granted(response: &DevResponse) -> bool {
    response.ok && response.data.as_ref().is_some_and(|snapshot| snapshot.available)
}

#[component]
pub(super) fn DevControlsButton(workspace: Signal<String>) -> Element {
    let mut available = use_signal(|| false);
    let mut workspace = workspace;
    use_future(move || async move {
        let raw = invoke("get_dev_recording_visibility", JsValue::UNDEFINED).await;
        if let Ok(response) = serde_wasm_bindgen::from_value::<DevResponse>(raw) {
            available.set(dev_access_granted(&response));
        }
    });
    if !available() {
        return rsx! {};
    }
    rsx! {
        button {
            r#type: "button",
            title: "Developer controls",
            aria_label: "Open developer controls",
            onclick: move |_| workspace.set("dev-controls".into()),
            lucide_dioxus::Bug { size: 22, stroke_width: 2 }
        }
    }
}

#[component]
pub(super) fn DevControlsScreen(workspace: Signal<String>, recording: bool) -> Element {
    let mut workspace = workspace;
    let mut controls = use_signal(Vec::<DevControl>::new);
    let mut available = use_signal(|| false);
    let mut load_error = use_signal(String::new);
    use_future(move || async move {
        // Ask the native build, not the WASM build profile. Dev Tauri can serve
        // an optimized frontend, while release Tauri must always hide this UI.
        let raw = invoke("get_dev_recording_visibility", JsValue::UNDEFINED).await;
        if let Ok(response) = serde_wasm_bindgen::from_value::<DevResponse>(raw) {
            if response.ok {
                if let Some(snapshot) = response.data {
                    if !snapshot.available {
                        workspace.set("recorder".into());
                        return;
                    }
                    available.set(snapshot.available);
                    controls.set(snapshot.controls);
                    return;
                }
            }
        }
        load_error
            .set("Could not load developer controls. Return to the recorder and try again.".into());
    });
    rsx! {
        main { class: "settings-page",
            header { class: "settings-screen-header",
                div { class: "settings-back-area",
                    button {
                        r#type: "button",
                        class: "app-back-button",
                        title: "Back to recorder",
                        aria_label: "Back to recorder",
                        onclick: move |_| workspace.set("recorder".into()),
                        ArrowLeft { size: 18, stroke_width: 2 }
                    }
                    h1 { "Developer controls" }
                }
            }
            div { class: "settings-page-content",
                if available() {
                    section { class: "settings-panel",
                        div { class: "panel-heading",
                            h3 { "Recording visibility" }
                            p { "Dev only. Applies immediately; resets when Kelios restarts." }
                            p {
                                "Exclusion On hides UI from screen capture. Off can record private notes and other UI. Stop recording before changing these controls."
                            }
                        }
                        for (group, heading) in [("desktop", "Desktop visibility"), ("capture", "Exclude from screen capture")] {
                            div { class: "panel-heading", h3 { "{heading}" } }
                            for control in controls.read().iter().filter(|control| control.group == group).cloned() {
                                DevRecordingToggle { key: "{control.id}", control, recording }
                            }
                        }
                    }
                } else {
                    section { class: "settings-panel",
                        div { class: "panel-heading",
                            if load_error.read().is_empty() { p { "Loading developer controls…" } }
                            else { p { role: "alert", "{load_error}" } }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn DevRecordingToggle(control: DevControl, recording: bool) -> Element {
    let mut enabled = use_signal(|| control.enabled);
    let mut pending = use_signal(|| false);
    let mut error = use_signal(String::new);
    let id = control.id.clone();
    rsx! {
        div { class: "format-row",
            div { class: "setting-copy",
                span { class: "format-label", "{control.label}" }
                if control.group == "desktop" {
                    span { class: "setting-note setting-note-wrap", "Off uses normal recording behavior." }
                }
                if !error.read().is_empty() {
                    span { class: "setting-note setting-note-wrap", role: "alert", "{error}" }
                }
            }
            div { class: "segmented", role: "group", aria_label: "{control.label}",
                for (value, label) in [(true, "On"), (false, "Off")] {
                    button {
                        r#type: "button",
                        class: if enabled() == value { "seg active" } else { "seg" },
                        aria_pressed: enabled() == value,
                        disabled: recording || pending(),
                        onclick: {
                            let id = id.clone();
                            move |_| {
                                if recording || pending() || enabled() == value { return; }
                                pending.set(true);
                                error.set(String::new());
                                let id = id.clone();
                                spawn(async move {
                                    let args = serde_wasm_bindgen::to_value(&DevControlArgs { id, enabled: value }).unwrap();
                                    match serde_wasm_bindgen::from_value::<Ack>(invoke("set_dev_recording_visibility", args).await) {
                                        Ok(response) if response.ok => enabled.set(value),
                                        Ok(response) => error.set(response.error.unwrap_or_else(|| "Could not change developer visibility.".into())),
                                        Err(_) => error.set("Unexpected developer visibility response.".into()),
                                    }
                                    pending.set(false);
                                });
                            }
                        },
                        "{label}"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn developer_button_requires_native_development_access() {
        let response = |ok, available| DevResponse {
            ok,
            data: Some(DevSnapshot { available, controls: Vec::new() }),
        };
        assert!(dev_access_granted(&response(true, true)));
        assert!(!dev_access_granted(&response(true, false)));
        assert!(!dev_access_granted(&response(false, true)));
        assert!(!dev_access_granted(&DevResponse { ok: true, data: None }));
    }
}
