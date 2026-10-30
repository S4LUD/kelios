use super::*;

pub(super) fn auxiliary_window() -> Option<Element> {
    if window_hash_is("#projects") {
        set_transparent_document_background();
        return Some(rsx! { ProjectPicker {} });
    }
    if is_bubble_window() {
        set_transparent_document_background();
        return Some(rsx! { Bubble {} });
    }
    if window_hash_is("#countdown") {
        set_transparent_document_background();
        return Some(rsx! { CountdownOverlay {} });
    }
    if window_hash_is("#controls") {
        set_transparent_document_background();
        return Some(rsx! { RecordingControls {} });
    }
    if window_hash_is("#camera-controls-menu") {
        set_transparent_document_background();
        return Some(rsx! { CameraControlsMenu {} });
    }
    if window_hash_is("#microphone-controls-menu") {
        set_transparent_document_background();
        return Some(rsx! { MicrophoneControlsMenu {} });
    }
    if window_hash_is("#recording-delete-confirmation") {
        set_transparent_document_background();
        return Some(rsx! { RecordingDeleteConfirmation {} });
    }
    if window_hash_is("#recording-preview") {
        set_transparent_document_background();
        return Some(rsx! { RecordingPreview {} });
    }
    if window_hash_is("#annotations") {
        set_transparent_document_background();
        return Some(rsx! { annotation_overlay::AnnotationOverlay {} });
    }
    if window_hash_is("#area-selection") {
        set_transparent_document_background();
        return Some(rsx! { AreaSelectionOverlay {} });
    }
    if window_hash_is("#teleprompter") {
        set_transparent_document_background();
        return Some(rsx! { TeleprompterOverlay {} });
    }
    if window_hash_is("#invisible-notes") {
        set_transparent_document_background();
        return Some(rsx! { InvisibleNotesOverlay {} });
    }
    if window_hash_is("#live-transcript") {
        set_transparent_document_background();
        return Some(rsx! { LiveTranscriptOverlay {} });
    }
    None
}

pub(super) fn window_hash_is(hash: &str) -> bool {
    web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .as_deref()
        == Some(hash)
}

pub(super) fn set_transparent_document_background() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if let Some(root) = document.document_element() {
        let _ = root.set_attribute(
            "style",
            "background: transparent !important; background-image: none !important;",
        );
    }
    if let Some(body) = document.body() {
        let _ = body.set_attribute(
            "style",
            "background: transparent !important; background-image: none !important;",
        );
    }
}

pub(super) fn is_bubble_window() -> bool {
    (|| {
        let loc = web_sys::window()?.location();
        if loc.hash().ok().as_deref() == Some("#bubble") {
            return Some(true);
        }
        Some(loc.search().ok().as_deref() == Some("?bubble"))
    })()
    .unwrap_or(false)
}

pub(super) fn CountdownOverlay() -> Element {
    let mut countdown = use_signal(|| (3u64, 0u64));

    use_future(move || async move {
        set_transparent_document_background();
        let mut previous = 0u64;
        let mut animation = 0u64;
        loop {
            let raw = invoke("get_countdown_state", JsValue::UNDEFINED).await;
            match serde_wasm_bindgen::from_value::<CountdownState>(raw) {
                Ok(state) if state.value > 0 && !state.skipped => {
                    if state.value != previous {
                        animation = animation.wrapping_add(1);
                        countdown.set((state.value, animation));
                        previous = state.value;
                    }
                }
                _ => previous = 0,
            }
            sleep_ms(50).await;
        }
    });

    let shown = countdown();
    let countdown_value = shown.0;
    rsx! {
        Stylesheets {}
        div {
            class: "countdown-backdrop countdown-screen",
            role: "dialog",
            aria_modal: "true",
            div { class: "countdown-card",
                div { class: "countdown-number-frame",
                  strong {
                    id: "countdown-value",
                    class: if shown.1 % 2 == 0 {
                        "countdown-number countdown-tick-even"
                    } else {
                        "countdown-number countdown-tick-odd"
                    },
                    "{countdown_value}"
                  }
                }
                button {
                    class: "countdown-skip",
                    onclick: move |_| async move {
                        let _ = invoke("skip_countdown", JsValue::UNDEFINED).await;
                    },
                    "Skip countdown"
                }
            }
        }
    }
}

fn use_native_monitor_preview(canvas:&'static str,mut live:Signal<bool>) -> (Signal<bool>,Signal<String>) {
    let mut native=use_signal(||false);
    let mut error=use_signal(String::new);
    let mut evaluator=use_signal(||None::<document::Eval>);
    use_future(move ||async move {
        let mode=invoke("get_source_preview_mode",JsValue::UNDEFINED).await;
        if mode.as_string().as_deref()!=Some("gpu") {return;}
        native.set(true);
        let mut controller=document::eval(include_str!("../../../assets/native-live-preview.js"));
        evaluator.set(Some(controller));let _=controller.send(serde_json::json!({"canvas":canvas}));
        #[derive(Deserialize)]struct NativeStatus {status:i8}
        while let Ok(status)=controller.recv::<NativeStatus>().await {
            let present=status.status==1;if *live.peek()!=present {live.set(present);}
            if status.status<0 {error.set("Native GPU preview unavailable.".into());}
            else if !error.peek().is_empty() {error.set(String::new());}
        }
    });
    use_drop(move ||{if let Some(controller)=*evaluator.peek(){let _=controller.send(serde_json::json!({"stop":true}));}});
    (native,error)
}

pub(super) fn RecordingPreview() -> Element {
    let mut live = use_signal(|| false);
    let (native,native_error)=use_native_monitor_preview("recording-preview-canvas",live);

    use_future(move || async move {
        set_transparent_document_background();
        let mut last_sequence = None;
        loop {
            if *native.peek() {sleep_ms(250).await;continue;}
            let preview_active = serde_wasm_bindgen::from_value::<StatusInfo>(
                invoke("get_status", JsValue::UNDEFINED).await,
            )
            .map(|status| status.recording && status.live_preview)
            .unwrap_or(false);
            if !preview_active {
                live.set(false);
                last_sequence = None;
                sleep_ms(250).await;
                continue;
            }
            let args = serde_wasm_bindgen::to_value(&CameraFrameArgs {
                after: last_sequence,
            })
            .unwrap();
            let raw = invoke("get_recording_preview_frame", args).await;
            if *native.peek() {continue;}
            if let Some(sequence) = blit_rgba_frame(&raw, "recording-preview-canvas") {
                last_sequence = Some(sequence);
                live.set(true);
            }
            sleep_ms(33).await;
        }
    });

    rsx! {
        Stylesheets {}
        div {
            class: "recording-preview-shell",
            canvas {
                id: "recording-preview-canvas",
                role: "img",
                aria_label: "Live recording output preview",
                class: if live() {
                    "recording-preview-canvas live"
                } else {
                    "recording-preview-canvas"
                },
                width: "1280",
                height: "720"
            }
            if !live() {
                p {
                    class: "recording-preview-loading",
                    if !native_error.read().is_empty() {"{native_error}"} else {"Starting live preview…"}
                }
            }
            div {
                class: "recording-preview-drag-surface",
                "data-tauri-drag-region": true,
                aria_hidden: "true"
            }
        }
    }
}

pub(super) fn Bubble() -> Element {
    let mut live = use_signal(|| false);
    let (native,native_error)=use_native_monitor_preview("cam-preview",live);
    let mut shape = use_signal(|| String::from("circle"));
    let mut shape_busy = use_signal(|| false);
    let mut menu_open = use_signal(|| false);
    let mut zoom_mode = use_signal(|| false);

    use_future(move || async move {
        loop {
            if let Ok(appearance) = serde_wasm_bindgen::from_value::<BubbleAppearance>(
                invoke("get_bubble_appearance", JsValue::UNDEFINED).await,
            ) && !shape_busy()
            {
                shape.set(appearance.shape);
            }
            sleep_ms(500).await;
        }
    });

    // Transparent window chrome: the tile floats bare on the screen.
    // Camera frames arrive via the backend preview while recording.
    use_future(move || async move {
        set_transparent_document_background();
        let mut last_sequence = None;
        let mut idle_polls = 0u32;
        loop {
            if *native.peek() {sleep_ms(250).await;continue;}
            let args = serde_wasm_bindgen::to_value(&CameraFrameArgs {
                after: last_sequence,
            })
            .unwrap();
            let raw = invoke("get_camera_frame", args).await;
            if *native.peek() {continue;}
            if let Some(sequence) = blit_rgba_frame(&raw, "cam-preview") {
                last_sequence = Some(sequence);
                idle_polls = 0;
                if !*live.peek() {live.set(true);}
            } else {
                idle_polls = idle_polls.saturating_add(1);
                if idle_polls > 120 {
                    live.set(false);
                }
            }
            // Poll at display cadence, but binary IPC transfers only when the
            // camera sequence changes (normally 30 frames per second).
            next_animation_frame().await;
        }
    });

    rsx! {
        Stylesheets {}
        div {
            class: "bubble-shell",
            div {
                class: match shape().as_str() {
                    "circle" => "bubble-preview bubble-circle",
                    "portrait" => "bubble-preview bubble-rectangle bubble-portrait",
                    _ => "bubble-preview bubble-rectangle",
                },
                "data-tauri-drag-region": true,
                canvas {
                    id: "cam-preview",
                    class: "bubble-canvas",
                    width: "480",
                    height: "270",
                    "data-tauri-drag-region": true,
                }
                if !live() {
                    p { class: "bubble-caption",if !native_error.read().is_empty(){"{native_error}"}else{"No camera signal"} }
                }
            }
            div {
                class: "bubble-controller",
                div {
                    class: if menu_open() { "bubble-control-pill open" } else { "bubble-control-pill" },
                    super::camera_zoom::CameraZoomControl {compact:true,visible:menu_open()&&zoom_mode()}
                    if !zoom_mode() {
                    button {
                        class: "bubble-control-button",
                        title: "Make camera smaller",
                        aria_label: "Make camera smaller",
                        tabindex: if menu_open() { "0" } else { "-1" },
                        onclick: move |_| async move {
                            let args = serde_wasm_bindgen::to_value(&BubbleResizeArgs { delta: -1 })
                                .unwrap();
                            let _ = invoke("resize_camera_bubble", args).await;
                        },
                        Minus { class: "bubble-control-icon", size: 14, stroke_width: 3 }
                    }
                    button {
                        class: "bubble-control-button bubble-shape-button",
                        title: match shape().as_str() {
                            "circle" => "Switch to landscape rectangle",
                            "rectangle" => "Switch to portrait rectangle",
                            _ => "Switch to circle",
                        },
                        aria_label: match shape().as_str() {
                            "circle" => "Switch camera preview to landscape rectangle",
                            "rectangle" => "Switch camera preview to portrait rectangle",
                            _ => "Switch camera preview to circle",
                        },
                        disabled: shape_busy(),
                        tabindex: if menu_open() { "0" } else { "-1" },
                        onclick: move |_| async move {
                            if shape_busy() {
                                return;
                            }
                            shape_busy.set(true);
                            let previous = shape();
                            let next = match previous.as_str() {
                                "circle" => String::from("rectangle"),
                                "rectangle" => String::from("portrait"),
                                _ => String::from("circle"),
                            };
                            // Commit the correct mask before native bounds
                            // change, preventing a circular preview from being
                            // stretched into an oval for one paint.
                            shape.set(next);
                            next_animation_frame().await;
                            let raw = invoke("toggle_camera_shape", JsValue::UNDEFINED).await;
                            if let Ok(response) = serde_wasm_bindgen::from_value::<BubbleAppearanceResp>(raw)
                                && response.ok
                                && let Some(appearance) = response.data
                            {
                                shape.set(appearance.shape);
                            } else {
                                shape.set(previous);
                            }
                            shape_busy.set(false);
                        },
                        if shape() == "circle" {
                            RectangleHorizontal { class: "bubble-control-icon", size: 14, stroke_width: 3 }
                        } else if shape() == "rectangle" {
                            RectangleVertical { class: "bubble-control-icon", size: 14, stroke_width: 3 }
                        } else {
                            Circle { class: "bubble-control-icon", size: 14, stroke_width: 3 }
                        }
                    }
                    button {
                        class: "bubble-control-button bubble-plus-button",
                        title: "Make camera larger",
                        aria_label: "Make camera larger",
                        tabindex: if menu_open() { "0" } else { "-1" },
                        onclick: move |_| async move {
                            let args = serde_wasm_bindgen::to_value(&BubbleResizeArgs { delta: 1 })
                                .unwrap();
                            let _ = invoke("resize_camera_bubble", args).await;
                        },
                        Plus { class: "bubble-control-icon", size: 14, stroke_width: 3 }
                    }
                    }
                    button {class:"bubble-control-button",r#type:"button",aria_label:if zoom_mode(){"Show bubble size and shape controls"}else{"Show camera image zoom controls"},title:if zoom_mode(){"Bubble size and shape"}else{"Camera image zoom (preview and recording)"},aria_pressed:zoom_mode(),tabindex:if menu_open(){"0"}else{"-1"},onclick:move |_|zoom_mode.toggle(),
                        if zoom_mode(){Camera {class:"bubble-control-icon",size:14}}else{lucide_dioxus::ScanSearch {class:"bubble-control-icon",size:14}}
                    }
                    button {
                        class: if menu_open() { "bubble-menu-button open" } else { "bubble-menu-button" },
                        title: if menu_open() { "Close camera options" } else { "Show camera options" },
                        aria_label: if menu_open() { "Close camera options" } else { "Show camera options" },
                        aria_expanded: menu_open(),
                        onclick: move |_| menu_open.toggle(),
                        if menu_open() {
                            X { class: "bubble-menu-icon", size: 14, stroke_width: 3 }
                        } else {
                            Ellipsis { class: "bubble-menu-icon", size: 14, stroke_width: 3 }
                        }
                    }
                }
            }
        }
    }
}
