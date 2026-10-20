use super::*;

#[component]
pub(super) fn CameraZoomControl(
    #[props(default)] compact: bool,
    #[props(default = true)] visible: bool,
) -> Element {
    let mut draft = use_signal(|| 100u16);
    let mut accepted = use_signal(|| 100u16);
    let mut loaded = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut error = use_signal(String::new);
    use_future(move || async move {
        loop {
            let started = *accepted.peek();
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(
                invoke("get_status", JsValue::UNDEFINED).await,
            ) {
                let incoming = info.camera_zoom_percent;
                if (100..=300).contains(&incoming)
                    && (!loaded()
                        || (!saving()
                            && *draft.peek() == *accepted.peek()
                            && started == *accepted.peek()))
                {
                    draft.set(incoming);
                    accepted.set(incoming);
                    loaded.set(true);
                }
            }
            sleep_ms(500).await;
        }
    });
    // Remains mounted when the toolbar changes mode or the recorder popup
    // closes. Serialize/coalesce writes; failed older writes cannot erase edits.
    use_future(move || async move {
        loop {
            sleep_ms(25).await;
            if !loaded() || *draft.peek() == *accepted.peek() {
                continue;
            }
            let submitted = *draft.peek();
            sleep_ms(60).await;
            if submitted != *draft.peek() {
                continue;
            }
            saving.set(true);
            let args =
                serde_wasm_bindgen::to_value(&serde_json::json!({"percent":submitted})).unwrap();
            let result =
                serde_wasm_bindgen::from_value::<Ack>(invoke("set_camera_zoom", args).await);
            let success = result.as_ref().is_ok_and(|v| v.ok);
            let (saved, next) =
                finish_zoom_save(submitted, *draft.peek(), *accepted.peek(), success);
            accepted.set(saved);
            draft.set(next);
            error.set(if success {
                String::new()
            } else {
                result
                    .ok()
                    .and_then(|v| v.error)
                    .unwrap_or_else(|| "Could not save camera zoom. Try again.".into())
            });
            saving.set(false);
        }
    });
    let text = format!("{:.1}×", draft() as f64 / 100.0);
    rsx! {
        div {class:if compact {"camera-zoom-compact"}else{"camera-zoom-control"},hidden:!visible,
            if compact {
                button {class:"bubble-control-button",r#type:"button",title:"Zoom camera image out (does not resize bubble)",aria_label:"Zoom camera image out",disabled:!loaded()||draft()<=100,onclick:move |_|draft.set(draft().saturating_sub(10).max(100)),Minus {class:"bubble-control-icon",size:14}}
                button {class:"bubble-control-button camera-zoom-reset",r#type:"button",title:if error().is_empty(){"Reset camera image zoom to 1×".to_owned()}else{error()},aria_label:"Camera image zoom {text}; reset to 1×",disabled:!loaded(),onclick:move |_|draft.set(100),"{text}"}
                button {class:"bubble-control-button",r#type:"button",title:"Zoom camera image in (also applies to recording)",aria_label:"Zoom camera image in",disabled:!loaded()||draft()>=300,onclick:move |_|draft.set((draft()+10).min(300)),Plus {class:"bubble-control-icon",size:14}}
            } else {
                label {class:"camera-enhance-control",span {"Camera zoom" output {"{text}"}}
                    SettingsSlider {class:"camera-content-zoom-slider",aria_label:"Camera content zoom",value:draft() as f64,min:100.0,max:300.0,step:10.0,disabled:!loaded(),oninput:move |v:f64|draft.set((v as u16).clamp(100,300)),oncommit:move |v:f64|draft.set((v as u16).clamp(100,300))}
                }
            }
            if !error().is_empty() {span {class:if compact {"camera-zoom-sr-error"}else{"camera-panel-error"},role:"alert","{error}"}}
        }
    }
}

fn finish_zoom_save(submitted: u16, draft: u16, saved: u16, success: bool) -> (u16, u16) {
    if success {
        (submitted, draft)
    } else {
        (saved, if draft == submitted { saved } else { draft })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn queued_zoom_edits_and_reset_survive_old_ack_or_failure() {
        assert_eq!(finish_zoom_save(150, 200, 100, true), (150, 200));
        assert_eq!(finish_zoom_save(150, 100, 100, true), (150, 100));
        assert_eq!(finish_zoom_save(150, 200, 100, false), (100, 200));
        assert_eq!(finish_zoom_save(150, 150, 100, false), (100, 100));
    }
}
