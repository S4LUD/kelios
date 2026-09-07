#![allow(non_snake_case)]

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

static CSS: Asset = asset!("/assets/styles.css");

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"])]
    async fn invoke(cmd: &str, args: JsValue) -> JsValue;
}

/// wasm-compatible sleep.
async fn sleep_ms(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(promise).await;
}

#[derive(Deserialize, Clone, PartialEq, Default)]
struct StatusInfo {
    recording: bool,
    elapsed_ms: u64,
    frames_captured: u64,
    frames_encoded: u64,
    frames_dropped: u64,
    zoom_active: bool,
    zoom_scale: f32,
    zoom_preset: String,
}

#[derive(Deserialize, Clone)]
struct RecordingDone {
    output_path: String,
    format: String,
    frames_written: u64,
    backend: String,
    fps: u32,
    duration_s: f64,
}

#[derive(Serialize)]
struct StartArgs<'a> {
    format: &'a str,
    fps: &'a str,
    idle_zoom: bool,
}

/// Mirrors the engine's `OpResult<T>` payload (errors ride in-band).
#[derive(Deserialize)]
struct StartResp {
    ok: bool,
    error: Option<String>,
}

#[derive(Deserialize)]
struct StopResp {
    ok: bool,
    data: Option<RecordingDone>,
    error: Option<String>,
}

fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

pub fn App() -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut done = use_signal(|| None::<RecordingDone>);
    let error = use_signal(|| String::new());
    let busy = use_signal(|| false);
    let mut format = use_signal(|| String::from("mp4"));
    let mut fps = use_signal(|| String::from("auto"));
    let mut idle_zoom = use_signal(|| true);

    // Poll engine status twice a second.
    use_future(move || async move {
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                status.set(info);
            }
            sleep_ms(500).await;
        }
    });

    let start = move |_| {
        to_owned![busy, error, done, format, fps, idle_zoom];
        async move {
            busy.set(true);
            error.set(String::new());
            done.set(None);
            let args = serde_wasm_bindgen::to_value(&StartArgs {
                format: &format.read().clone(),
                fps: &fps.read().clone(),
                idle_zoom: *idle_zoom.read(),
            })
            .unwrap();
            let raw = invoke("start_recording", args).await;
            match serde_wasm_bindgen::from_value::<StartResp>(raw) {
                Ok(res) if res.ok => {}
                Ok(res) => {
                    error.set(res.error.unwrap_or_else(|| String::from("failed to start")))
                }
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
            busy.set(false);
        }
    };

    let stop = move |_| {
        to_owned![busy, error, done];
        async move {
            busy.set(true);
            error.set(String::new());
            let raw = invoke("stop_recording", JsValue::UNDEFINED).await;
            match serde_wasm_bindgen::from_value::<StopResp>(raw) {
                Ok(StopResp { ok: true, data, .. }) => {
                    match data {
                        Some(info) => {
                            done.set(Some(info));
                            // Toast, not a banner: dismiss itself after a bit.
                            spawn(async move {
                                sleep_ms(6000).await;
                                done.set(None);
                            });
                        }
                        None => error.set(String::from("could not read recording info")),
                    }
                }
                Ok(StopResp { ok: false, error: Some(msg), .. }) => error.set(msg),
                _ => error.set(String::from("unexpected response from engine")),
            }
            busy.set(false);
        }
    };

    let recording = status.read().recording;
    let elapsed = fmt_duration(status.read().elapsed_ms);
    let encoded = status.read().frames_encoded;
    let dropped = status.read().frames_dropped;
    let zoom_scale = status.read().zoom_scale;
    let zoom_preset = status.read().zoom_preset.clone();
    let zoom_active = status.read().zoom_active;

    rsx! {
        link { rel: "stylesheet", href: CSS }
        main {
            class: "container",
            header {
                class: "header",
                div {
                    span { class: "eyebrow", "Hey, champ!" }
                    h1 { "Kelios" span { class: "dot", "." } }
                }
                span {
                    class: if recording { "badge live" } else { "badge" },
                    {if recording { "REC" } else { "IDLE" }}
                }
            }

            section {
                class: if recording { "hero live" } else { "hero" },
                div {
                    class: "hero-text",
                    if recording {
                        h2 { "You're " span { class: "pop", "live!" } }
                    } else {
                        h2 { "Let's get " span { class: "pop", "recording!" } }
                    }
                    p { class: "hero-sub",
                        {if recording {
                            format!("{elapsed} on the clock — looking smooth.")
                        } else {
                            String::from("Buttery cursor-following zoom, live on your hotkeys.")
                        }}
                    }
                }
                div {
                    class: "actions",
                    button {
                        class: if recording { "primary hidden" } else { "primary" },
                        disabled: busy() || recording,
                        onclick: start,
                        "Start recording"
                    }
                    button {
                        class: if recording { "danger" } else { "danger hidden" },
                        disabled: busy() || !recording,
                        onclick: stop,
                        "Stop recording"
                    }
                }
            }

            p { class: "hint",
                "Record the primary monitor at your display's refresh rate "
                "(Auto, e.g. 75 Hz → 75 fps) or pin 24/30/60 fps. While recording: "
                b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "Shift+F8" } " → 4×. "
                "Press the combo again to zoom back out. The zoom follows your cursor; "
                "with auto zoom on, an idle mouse releases the zoom and movement zooms back in."
            }

            div {
                class: "stats",
                div { class: "stat s-sky", span { class: "label", "Elapsed" } span { class: "value", "{elapsed}" } }
                div { class: "stat s-grape", span { class: "label", "Frames" } span { class: "value", "{encoded}" } }
                div { class: "stat s-peach", span { class: "label", "Dropped" }
                    span { class: if dropped == 0 { "value good" } else { "value bad" }, "{dropped}" } }
                div { class: "stat s-sunny", span { class: "label", "Zoom" }
                    span { class: if zoom_active { "value zoom" } else { "value" },
                        "{zoom_scale:.2}× {zoom_preset}" } }
            }

            div {
                class: "format-row",
                span { class: "format-label", "Output format" }
                div {
                    class: "segmented",
                    button {
                        class: if format.read().as_str() == "mp4" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| format.set(String::from("mp4")),
                        "MP4"
                    }
                    button {
                        class: if format.read().as_str() == "mkv" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| format.set(String::from("mkv")),
                        "MKV"
                    }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "Frame rate" }
                div {
                    class: "segmented",
                    button {
                        class: if fps.read().as_str() == "auto" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| fps.set(String::from("auto")),
                        "Auto"
                    }
                    button {
                        class: if fps.read().as_str() == "24" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| fps.set(String::from("24")),
                        "24"
                    }
                    button {
                        class: if fps.read().as_str() == "30" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| fps.set(String::from("30")),
                        "30"
                    }
                    button {
                        class: if fps.read().as_str() == "60" { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| fps.set(String::from("60")),
                        "60"
                    }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "Auto zoom on idle" }
                div {
                    class: "segmented",
                    button {
                        class: if *idle_zoom.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| idle_zoom.set(true),
                        "On"
                    }
                    button {
                        class: if !*idle_zoom.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| idle_zoom.set(false),
                        "Off"
                    }
                }
            }

            // Start/stop live in the hero card above.

            if !error.read().is_empty() {
                p { class: "error", "{error}" }
            }

            if let Some(info) = done.read().as_ref() {
                div {
                    class: "toast",
                    role: "status",
                    button {
                        class: "toast-close",
                        onclick: move |_| done.set(None),
                        "×"
                    }
                    b { "Recording saved" }
                    div { class: "done-row", "File: " span { class: "mono", "{info.output_path}" } }
                    div { class: "done-row",
                        "Duration: {info.duration_s:.1}s · {info.frames_written} frames · {info.backend} · {info.fps} fps · .{info.format}" }
                }
            }
        }
    }
}
