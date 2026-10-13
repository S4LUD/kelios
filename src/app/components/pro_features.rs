use super::*;

/// Display hints only. Every paid operation is authorized again natively.
#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
pub(super) struct FeatureAccess {
    pub high_export: bool,
    pub source_export: bool,
    pub smart_zoom: bool,
    pub advanced_cursor: bool,
    pub advanced_camera: bool,
    pub ai_editing: bool,
}
#[derive(Clone, Copy)]
pub(super) struct ProUi {
    pub access: Signal<FeatureAccess>,
    pub prompt: Signal<Option<String>>,
}
impl ProUi {
    pub fn access(self) -> FeatureAccess {
        (self.access)()
    }
}
#[derive(Deserialize)]
struct FeatureReply {
    ok: bool,
    data: Option<FeatureAccess>,
}
pub(super) fn use_pro_ui() {
    let access = use_signal(FeatureAccess::default);
    let prompt = use_signal(|| None::<String>);
    use_context_provider(|| ProUi { access, prompt });
}
pub(super) fn pro_ui() -> ProUi {
    consume_context::<ProUi>()
}
pub(super) fn request_pro(reason: &str) {
    let mut ui = pro_ui();
    ui.prompt.set(Some(reason.to_string()));
}

#[component]
pub(super) fn ProFeatures() -> Element {
    let mut ui = pro_ui();
    let mut key = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut error = use_signal(String::new);
    use_future(move || async move {
        loop {
            if let Ok(reply) = serde_wasm_bindgen::from_value::<FeatureReply>(
                invoke("get_license_features", JsValue::UNDEFINED).await,
            ) {
                if reply.ok {
                    if let Some(next) = reply.data {
                        if *ui.access.peek() != next {
                            ui.access.set(next);
                        }
                    }
                }
            }
            sleep_ms(2000).await;
        }
    });
    use_effect(move || {
        let show = ui.prompt.read().is_some();
        let _ = document::eval(&format!(
            "requestAnimationFrame(() => {{ const d=document.getElementById('pro-activation-dialog'); if(d) {{ if({show}&&!d.open)d.showModal(); else if(!{show}&&d.open)d.close(); }} }});"
        ));
        if !show {
            key.set(String::new());
            error.set(String::new());
        }
    });
    rsx! {
        dialog { id: "pro-activation-dialog", class: "license-dialog pro-activation-dialog",
            aria_labelledby: "pro-activation-title",
            oncancel: move |event| { event.prevent_default(); if !busy() { ui.prompt.set(None); } },
            div { class: "license-dialog-heading",
                h3 { id: "pro-activation-title", "Activate Pro" }
                button { class: "license-dialog-close", aria_label: "Close", disabled: busy(), onclick: move |_| ui.prompt.set(None), X { size: 17 } }
            }
            if let Some(reason) = ui.prompt.read().as_ref() { p { class: "pro-activation-copy", "{reason}" } }
            p { class: "pro-activation-copy", "Your recordings and projects stay available. Pro unlocks advanced exports, Smart Zoom export, AI editing and styling." }
            form { class: "license-activation-form", onsubmit: move |event| async move {
                event.prevent_default(); if busy() || key.read().trim().is_empty() { return; }
                busy.set(true); error.set(String::new());
                let args = serde_json::json!({"operation":"activate","licenseKey":key.read().trim().to_uppercase(),"deviceName":"Windows PC","contactEmail":null});
                let raw = invoke("update_license", serde_wasm_bindgen::to_value(&args).unwrap()).await;
                busy.set(false);
                match serde_wasm_bindgen::from_value::<serde_json::Value>(raw) {
                    Ok(reply) if reply["ok"] == true => {
                        if let Ok(features) = serde_json::from_value::<FeatureAccess>(reply["data"]["features"].clone()) { ui.access.set(features); }
                        key.set(String::new()); ui.prompt.set(None);
                    }
                    Ok(reply) => error.set(reply["error"].as_str().unwrap_or("Could not activate. Your key is still here.").into()),
                    Err(_) => error.set("Could not confirm activation. Your key is still here.".into()),
                }
            },
                label { r#for: "pro-license-key", "License key" }
                input { id: "pro-license-key", value: "{key}", placeholder: "Enter your license key", autocomplete: "off", spellcheck: "false", autofocus: true, disabled: busy(), oninput: move |event| key.set(event.value()) }
                if !error.read().is_empty() { p { class: "license-error", role: "alert", "{error}" } }
                div { class: "license-form-actions",
                    button { r#type: "button", class: "license-secondary", disabled: busy(), onclick: move |_| ui.prompt.set(None), "Not now" }
                    button { r#type: "submit", disabled: busy() || key.read().trim().is_empty(), if busy() { "Activating…" } else { "Activate" } }
                }
            }
        }
    }
}
