use super::*;

#[component]
pub(super) fn TeleprompterScreen(workspace: Signal<String>) -> Element {
    let mut workspace = workspace;
    let mut state = use_signal(TeleprompterSnapshot::default);
    let mut loaded = use_signal(|| false);
    let mut saving = use_signal(|| false);
    let mut save_revision = use_signal(|| 0u64);
    let mut notice = use_signal(String::new);
    let mut error = use_signal(String::new);

    use_future(move || async move {
        let mut last_revision = None;
        loop {
            let args = serde_wasm_bindgen::to_value(&TeleprompterStateArgs {
                after_revision: last_revision,
            })
            .unwrap();
            let raw = invoke("get_teleprompter_state", args).await;
            match serde_wasm_bindgen::from_value::<Option<TeleprompterSnapshot>>(raw) {
                Ok(Some(snapshot)) => {
                    last_revision = Some(snapshot.revision);
                    if !loaded() || (!saving() && notice().as_str() != "Saving…") {
                        state.set(snapshot);
                    } else {
                        let mut current = state.write();
                        current.visible = snapshot.visible;
                        current.playing = snapshot.playing;
                        current.revision = snapshot.revision;
                        current.reset_revision = snapshot.reset_revision;
                    }
                    error.set(String::new());
                }
                Ok(None) => {}
                Err(_) if !loaded() => {
                    error.set(String::from("Could not load the teleprompter."));
                }
                Err(_) => {}
            }
            loaded.set(true);
            sleep_ms(200).await;
        }
    });

    let mut queue_save = move |document: TeleprompterDocument| {
        state.write().document = document.clone();
        let revision = save_revision().wrapping_add(1);
        save_revision.set(revision);
        notice.set(String::from("Saving…"));
        spawn(async move {
            sleep_ms(450).await;
            if save_revision() != revision {
                return;
            }
            saving.set(true);
            match save_teleprompter_document(document).await {
                Ok(snapshot) => {
                    if save_revision() == revision {
                        state.set(snapshot);
                        notice.set(String::from("Saved"));
                        error.set(String::new());
                    }
                }
                Err(message) => {
                    if save_revision() == revision {
                        notice.set(String::new());
                        error.set(message);
                    }
                }
            }
            if save_revision() == revision {
                saving.set(false);
            }
        });
    };

    let go_back = move |_| {
        save_revision.set(save_revision().wrapping_add(1));
        let document = state.read().document.clone();
        spawn(async move {
            let _ = save_teleprompter_document(document).await;
            workspace.set(String::from("recorder"));
        });
    };

    let show_or_hide = move |_| {
        save_revision.set(save_revision().wrapping_add(1));
        let current = state.read().clone();
        spawn(async move {
            saving.set(true);
            let result = if current.visible {
                ack_command("hide_teleprompter", JsValue::UNDEFINED).await
            } else {
                match save_teleprompter_document(current.document).await {
                    Ok(snapshot) => {
                        state.set(snapshot);
                        ack_command("show_teleprompter", JsValue::UNDEFINED).await
                    }
                    Err(message) => Err(message),
                }
            };
            match result {
                Ok(()) => {
                    state.write().visible = !current.visible;
                    if current.visible {
                        state.write().playing = false;
                    }
                    error.set(String::new());
                }
                Err(message) => error.set(message),
            }
            saving.set(false);
        });
    };

    let reset_settings = move |_| {
        let script = state.read().document.script.clone();
        let document = TeleprompterDocument {
            script,
            ..TeleprompterDocument::default()
        };
        queue_save(document);
    };

    let current = state.read().clone();
    let word_count = current.document.script.split_whitespace().count();
    rsx! {
        main { class: "settings-page teleprompter-settings-page",
            header { class: "settings-screen-header teleprompter-settings-header",
                div { class: "settings-back-area",
                    button { class: "app-back-button", aria_label: "Back to recorder", title: "Back to recorder", onclick: go_back, ArrowLeft { size: 18, stroke_width: 2 } }
                    div { h1 { "Teleprompter" } p { "Your script stays visible to you and excluded from recordings." } }
                }
                div { class: "settings-save-area teleprompter-header-actions",
                    if !notice.read().is_empty() { span { class: "teleprompter-save-status", "{notice}" } }
                    button {
                        class: "app-primary-action",
                        disabled: !loaded() || saving() || (!current.visible && current.document.script.trim().is_empty()),
                        onclick: show_or_hide,
                        if current.visible { "Hide" } else { "Show teleprompter" }
                    }
                }
            }
            div { class: "settings-page-content teleprompter-settings-content",
                section { class: "settings-panel teleprompter-script-card",
                    label { r#for: "teleprompter-script", "Script" }
                    textarea {
                        id: "teleprompter-script",
                        style: "text-align: {current.document.alignment};",
                        maxlength: "200000",
                        placeholder: "Paste or write what you want to say…",
                        value: "{current.document.script}",
                        disabled: !loaded(),
                        oninput: move |event| {
                            let mut document = state.read().document.clone();
                            document.script = event.value();
                            queue_save(document);
                        }
                    }
                    div { class: "teleprompter-script-meta",
                        span { "{word_count} words" }
                        span { "Capture excluded" }
                    }
                }
                section { class: "settings-panel teleprompter-options-card",
                    TeleprompterRange { label: "Speed", value: current.document.speed, min: 10.0, max: 240.0, step: 2.0, suffix: "px/s", onchange: move |value: f64| { let mut document = state.read().document.clone(); document.speed = value; queue_save(document); } }
                    TeleprompterRange { label: "Text size", value: current.document.font_size as f64, min: 20.0, max: 96.0, step: 1.0, suffix: "px", onchange: move |value: f64| { let mut document = state.read().document.clone(); document.font_size = value.round() as u32; queue_save(document); } }
                    TeleprompterRange { label: "Line spacing", value: current.document.line_height, min: 1.1, max: 2.2, step: 0.1, suffix: "×", onchange: move |value: f64| { let mut document = state.read().document.clone(); document.line_height = value; queue_save(document); } }
                    TeleprompterRange { label: "Background", value: current.document.opacity as f64, min: 35.0, max: 100.0, step: 1.0, suffix: "%", onchange: move |value: f64| { let mut document = state.read().document.clone(); document.opacity = value.round() as u32; queue_save(document); } }
                    div { class: "format-row teleprompter-option-row",
                        div { class: "setting-copy", strong { class: "format-label", "Text alignment" } small { class: "setting-note", "Choose the easiest reading position" } }
                        div { class: "segmented",
                            button { class: if current.document.alignment == "left" { "seg active" } else { "seg" }, onclick: move |_| { let mut document = state.read().document.clone(); document.alignment = String::from("left"); queue_save(document); }, "Left" }
                            button { class: if current.document.alignment == "center" { "seg active" } else { "seg" }, onclick: move |_| { let mut document = state.read().document.clone(); document.alignment = String::from("center"); queue_save(document); }, "Center" }
                            button { class: if current.document.alignment == "right" { "seg active" } else { "seg" }, onclick: move |_| { let mut document = state.read().document.clone(); document.alignment = String::from("right"); queue_save(document); }, "Right" }
                        }
                    }
                    div { class: "format-row teleprompter-option-row",
                        div { class: "setting-copy", strong { class: "format-label", "Mirror text" } small { class: "setting-note", "Use with a physical teleprompter mirror" } }
                        div { class: "segmented",
                            button { class: if current.document.mirrored { "seg active" } else { "seg" }, onclick: move |_| { let mut document = state.read().document.clone(); document.mirrored = true; queue_save(document); }, "On" }
                            button { class: if !current.document.mirrored { "seg active" } else { "seg" }, onclick: move |_| { let mut document = state.read().document.clone(); document.mirrored = false; queue_save(document); }, "Off" }
                        }
                    }
                }
                button {
                    class: "teleprompter-reset-button",
                    disabled: !loaded() || saving(),
                    onclick: reset_settings,
                    RefreshCw { size: 16, stroke_width: 2 }
                    span { "Reset settings" }
                }
                if !error.read().is_empty() { p { class: "teleprompter-error", role: "alert", "{error}" } }
            }
        }
    }
}

#[component]
fn TeleprompterRange(
    label: String,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    suffix: String,
    onchange: EventHandler<f64>,
) -> Element {
    rsx! {
        label { class: "format-row teleprompter-option-row teleprompter-range-row",
            div { class: "setting-copy", strong { class: "format-label", "{label}" } small { class: "setting-note", "{value:.1}{suffix}" } }
            input { r#type: "range", min: "{min}", max: "{max}", step: "{step}", value: "{value}", oninput: move |event| if let Ok(value) = event.value().parse::<f64>() { onchange.call(value); } }
        }
    }
}

#[component]
pub(super) fn TeleprompterOverlay() -> Element {
    let mut state = use_signal(TeleprompterSnapshot::default);
    let mut ended = use_signal(|| false);

    use_future(move || async move {
        super::overlays::set_transparent_document_background();
        let mut last_reset = 0u64;
        let mut last_revision = None;
        loop {
            let args = serde_wasm_bindgen::to_value(&TeleprompterStateArgs {
                after_revision: last_revision,
            })
            .unwrap();
            let raw = invoke("get_teleprompter_state", args).await;
            if let Ok(Some(snapshot)) =
                serde_wasm_bindgen::from_value::<Option<TeleprompterSnapshot>>(raw)
            {
                if snapshot.reset_revision != last_reset {
                    set_teleprompter_scroll_top(0.0);
                    last_reset = snapshot.reset_revision;
                    ended.set(false);
                }
                if snapshot.playing {
                    ended.set(false);
                }
                last_revision = Some(snapshot.revision);
                state.set(snapshot);
            }
            sleep_ms(80).await;
        }
    });

    use_future(move || async move {
        let mut previous = js_sys::Date::now();
        let mut scroll_position = 0.0;
        loop {
            next_animation_frame().await;
            let now = js_sys::Date::now();
            let elapsed = ((now - previous) / 1000.0).clamp(0.0, 0.1);
            previous = now;
            if !state.read().playing {
                scroll_position = teleprompter_scroll_top();
                continue;
            }
            scroll_position += state.read().document.speed * elapsed;
            if set_teleprompter_scroll_top(scroll_position) && !ended() {
                ended.set(true);
                let args = serde_wasm_bindgen::to_value(&TeleprompterPlayingArgs { playing: false }).unwrap();
                let _ = invoke("set_teleprompter_playing", args).await;
            }
        }
    });

    let current = state.read().clone();
    let opacity = current.document.opacity as f64 / 100.0;
    rsx! {
        Stylesheets {}
        main { class: if current.playing { "teleprompter-overlay playing" } else { "teleprompter-overlay" }, style: "--teleprompter-opacity: {opacity}; --teleprompter-font-size: {current.document.font_size}px; --teleprompter-line-height: {current.document.line_height};",
            onpointerenter: move |_| async move { set_cursor_suppressed(true).await; },
            onpointerleave: move |_| async move { set_cursor_suppressed(false).await; },
            div { class: "teleprompter-drag-bar", "data-tauri-drag-region": true,
                onmousedown: move |_| { spawn(async move { let _ = ack_command("start_teleprompter_drag", JsValue::UNDEFINED).await; }); },
                span { "data-tauri-drag-region": true, "Teleprompter" }
                span { "data-tauri-drag-region": true, "{current.document.speed:.0} px/s" }
            }
            div { class: "teleprompter-guide", aria_hidden: "true" }
            div { id: "teleprompter-scroll", class: "teleprompter-scroll",
                article { class: if current.document.mirrored { "teleprompter-copy mirrored" } else { "teleprompter-copy" }, style: "text-align: {current.document.alignment};", "{current.document.script}" }
            }
            nav { class: "teleprompter-controls", aria_label: "Teleprompter controls",
                button { aria_label: "Restart", title: "Restart", onclick: move |_| { spawn(async move { let _ = ack_command("restart_teleprompter", JsValue::UNDEFINED).await; }); }, RefreshCw { size: 17, stroke_width: 2 } }
                button { aria_label: "Slower", title: "Slower", onclick: move |_| update_overlay_speed(state, -8.0), Minus { size: 18, stroke_width: 2 } }
                button { class: "teleprompter-play", aria_label: if current.playing { "Pause" } else { "Play" }, title: if current.playing { "Pause" } else { "Play" }, onclick: move |_| set_overlay_playing(!state.read().playing), if current.playing { Pause { size: 19, stroke_width: 2 } } else { Play { size: 19, stroke_width: 2 } } }
                button { aria_label: "Faster", title: "Faster", onclick: move |_| update_overlay_speed(state, 8.0), Plus { size: 18, stroke_width: 2 } }
                button { aria_label: "Close teleprompter", title: "Close teleprompter", onclick: move |_| { spawn(async move { let _ = ack_command("hide_teleprompter", JsValue::UNDEFINED).await; }); }, X { size: 18, stroke_width: 2 } }
            }
        }
    }
}

async fn save_teleprompter_document(
    document: TeleprompterDocument,
) -> Result<TeleprompterSnapshot, String> {
    let args = serde_wasm_bindgen::to_value(&TeleprompterSaveArgs { document }).unwrap();
    match serde_wasm_bindgen::from_value::<TeleprompterResp>(
        invoke("save_teleprompter", args).await,
    ) {
        Ok(response) if response.ok => response
            .data
            .ok_or_else(|| String::from("Teleprompter state was not returned.")),
        Ok(response) => Err(response
            .error
            .unwrap_or_else(|| String::from("Could not save the teleprompter."))),
        Err(_) => Err(String::from("Unexpected teleprompter response.")),
    }
}

async fn ack_command(command: &str, args: JsValue) -> Result<(), String> {
    match serde_wasm_bindgen::from_value::<Ack>(invoke(command, args).await) {
        Ok(response) if response.ok => Ok(()),
        Ok(response) => Err(response.error.unwrap_or_else(|| String::from("Command failed."))),
        Err(_) => Err(String::from("Unexpected command response.")),
    }
}

fn set_overlay_playing(playing: bool) {
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&TeleprompterPlayingArgs { playing }).unwrap();
        let _ = ack_command("set_teleprompter_playing", args).await;
    });
}

fn update_overlay_speed(mut state: Signal<TeleprompterSnapshot>, delta: f64) {
    let mut document = state.read().document.clone();
    document.speed = (document.speed + delta).clamp(10.0, 240.0);
    state.write().document = document.clone();
    spawn(async move {
        if let Ok(snapshot) = save_teleprompter_document(document).await {
            state.set(snapshot);
        }
    });
}

fn set_teleprompter_scroll_top(value: f64) -> bool {
    if let Some(element) = teleprompter_scroll_element() {
        let _ = js_sys::Reflect::set(
            element.as_ref(),
            &JsValue::from_str("scrollTop"),
            &JsValue::from_f64(value),
        );
        return value + f64::from(element.client_height())
            >= f64::from(element.scroll_height().saturating_sub(2));
    }
    false
}

fn teleprompter_scroll_top() -> f64 {
    teleprompter_scroll_element()
        .and_then(|element| {
            js_sys::Reflect::get(element.as_ref(), &JsValue::from_str("scrollTop"))
                .ok()?
                .as_f64()
        })
        .unwrap_or(0.0)
}

fn teleprompter_scroll_element() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("teleprompter-scroll")?
        .dyn_into()
        .ok()
}
