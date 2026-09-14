use super::*;

pub(super) fn auxiliary_window() -> Option<Element> {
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
    if window_hash_is("#recording-preview") {
        set_transparent_document_background();
        return Some(rsx! { RecordingPreview {} });
    }
    if window_hash_is("#annotations") {
        set_transparent_document_background();
        return Some(rsx! { annotation_overlay::AnnotationOverlay {} });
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
                strong {
                    id: "countdown-value",
                    class: if shown.1 % 2 == 0 {
                        "countdown-number countdown-tick-even"
                    } else {
                        "countdown-number countdown-tick-odd"
                    },
                    "{countdown_value}"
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

pub(super) fn RecordingControls() -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut control_busy = use_signal(|| false);

    use_future(move || async move {
        set_transparent_document_background();
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                if info.recording && !status.read().recording {
                    control_busy.set(false);
                }
                status.set(info);
            }
            // A short cadence makes the level-driven mic indicator feel
            // continuous without coupling it to the 30 fps preview stream.
            sleep_ms(80).await;
        }
    });

    let toggle_pause = move |_| async move {
        if control_busy() {
            return;
        }
        control_busy.set(true);
        let command = if status.read().paused {
            "resume_recording"
        } else {
            "pause_recording"
        };
        let _ = invoke(command, JsValue::UNDEFINED).await;
        control_busy.set(false);
    };

    let stop = move |_| async move {
        if control_busy() {
            return;
        }
        control_busy.set(true);
        let _ = invoke("stop_recording", JsValue::UNDEFINED).await;
        control_busy.set(false);
    };

    let toggle_mic = move |_| async move {
        if control_busy() || !status.read().mic_enabled {
            return;
        }
        control_busy.set(true);
        let args = serde_wasm_bindgen::to_value(&RecordingMicMuteArgs {
            muted: !status.read().mic_muted,
        })
        .unwrap();
        let _ = invoke("set_recording_microphone_muted", args).await;
        control_busy.set(false);
    };

    let current = status.read().clone();
    let mic_is_active = current.mic_enabled && !current.mic_muted && current.mic_level > 0.002;
    rsx! {
        Stylesheets {}
        div { class: "floating-recording-shell",
            div {
                class: "floating-recording-pill",
                "data-tauri-drag-region": true,
                onpointerenter: move |_| async move {
                    set_cursor_suppressed(true).await;
                },
                onpointerleave: move |_| async move {
                    set_cursor_suppressed(false).await;
                },
                div {
                    class: "floating-recording-status",
                    "data-tauri-drag-region": true,
                    onmousedown: move |_| async move {
                        let _ = invoke("start_recording_controls_drag", JsValue::UNDEFINED).await;
                    },
                    span { class: if current.paused { "recording-dot paused" } else { "recording-dot" } }
                    span { class: "recording-time", "{fmt_duration(current.elapsed_ms)}" }
                }
                button {
                    class: if current.mic_muted {
                        "floating-control-button mic muted"
                    } else if mic_is_active {
                        "floating-control-button mic active"
                    } else {
                        "floating-control-button mic"
                    },
                    title: if !current.mic_enabled {
                        "Microphone is off for this recording"
                    } else if current.mic_muted {
                        "Unmute microphone"
                    } else {
                        "Mute microphone"
                    },
                    aria_label: if current.mic_muted {
                        "Unmute microphone"
                    } else {
                        "Mute microphone"
                    },
                    aria_pressed: current.mic_muted,
                    disabled: control_busy() || !current.recording || !current.mic_enabled,
                    onclick: toggle_mic,
                    if current.mic_muted || !current.mic_enabled {
                        MicOff { size: 17, stroke_width: 2 }
                    } else {
                        Mic { size: 17, stroke_width: 2 }
                    }
                }
                button {
                    class: if current.annotation_active {
                        "floating-control-button annotate active"
                    } else if current.annotations_visible {
                        "floating-control-button annotate visible"
                    } else {
                        "floating-control-button annotate"
                    },
                    title: if current.annotation_active { "Finish drawing" } else { "Draw on screen" },
                    aria_label: if current.annotation_active { "Finish drawing" } else { "Draw on screen" },
                    aria_pressed: current.annotation_active,
                    disabled: control_busy() || !current.recording,
                    onclick: move |_| async move {
                        if control_busy() { return; }
                        control_busy.set(true);
                        let _ = invoke("toggle_annotation_mode", JsValue::UNDEFINED).await;
                        control_busy.set(false);
                    },
                    Pencil { size: 17, stroke_width: 2 }
                }
                button {
                    class: "floating-control-button",
                    disabled: control_busy() || !current.recording,
                    onclick: toggle_pause,
                    {if current.paused { "Resume" } else { "Pause" }}
                }
                button {
                    class: "floating-control-button stop",
                    disabled: control_busy() || !current.recording,
                    onclick: stop,
                    "Stop"
                }
            }
        }
    }
}

pub(super) fn RecordingPreview() -> Element {
    let mut live = use_signal(|| false);

    use_future(move || async move {
        set_transparent_document_background();
        let mut last_sequence = None;
        loop {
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
                    "Starting live preview…"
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
    let mut circle = use_signal(|| true);
    let mut menu_open = use_signal(|| false);

    // Transparent window chrome: the tile floats bare on the screen.
    // Camera frames arrive via the backend preview while recording.
    use_future(move || async move {
        set_transparent_document_background();
        let mut last_sequence = None;
        let mut idle_polls = 0u32;
        loop {
            let args = serde_wasm_bindgen::to_value(&CameraFrameArgs {
                after: last_sequence,
            })
            .unwrap();
            let raw = invoke("get_camera_frame", args).await;
            if let Some(sequence) = blit_rgba_frame(&raw, "cam-preview") {
                last_sequence = Some(sequence);
                idle_polls = 0;
                live.set(true);
            } else {
                idle_polls = idle_polls.saturating_add(1);
                if idle_polls > 120 {
                    live.set(false);
                }
            }
            // Poll at display cadence, but binary IPC transfers only when the
            // camera sequence changes (normally 30 frames per second).
            sleep_ms(16).await;
        }
    });

    rsx! {
        Stylesheets {}
        div {
            class: "bubble-shell",
            div {
                class: if circle() { "bubble-preview bubble-circle" } else { "bubble-preview bubble-rectangle" },
                "data-tauri-drag-region": true,
                canvas {
                    id: "cam-preview",
                    class: "bubble-canvas",
                    width: "480",
                    height: "270",
                    "data-tauri-drag-region": true,
                }
                if !live() {
                    p { class: "bubble-caption", "No camera signal" }
                }
            }
            div {
                class: "bubble-controller",
                div {
                    class: if menu_open() { "bubble-control-pill open" } else { "bubble-control-pill" },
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
                        title: if circle() { "Switch to rectangle" } else { "Switch to circle" },
                        aria_label: if circle() { "Switch camera preview to rectangle" } else { "Switch camera preview to circle" },
                        tabindex: if menu_open() { "0" } else { "-1" },
                        onclick: move |_| async move {
                            let raw = invoke("toggle_camera_shape", JsValue::UNDEFINED).await;
                            if let Ok(response) = serde_wasm_bindgen::from_value::<BubbleAppearanceResp>(raw) {
                                if response.ok {
                                    if let Some(appearance) = response.data {
                                        circle.set(appearance.circle);
                                    }
                                }
                            }
                        },
                        if circle() {
                            RectangleHorizontal { class: "bubble-control-icon", size: 14, stroke_width: 3 }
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
                    button {
                        class: if menu_open() { "bubble-menu-button open" } else { "bubble-menu-button" },
                        title: if menu_open() { "Close camera options" } else { "Show camera options" },
                        aria_label: if menu_open() { "Close camera options" } else { "Show camera options" },
                        aria_expanded: menu_open(),
                        onclick: move |_| menu_open.toggle(),
                        if menu_open() {
                            X { class: "bubble-menu-glyph", size: 14, stroke_width: 3 }
                        } else {
                            Ellipsis { class: "bubble-menu-glyph", size: 14, stroke_width: 3 }
                        }
                    }
                }
            }
        }
    }
}
