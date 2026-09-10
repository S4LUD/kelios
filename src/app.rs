#![allow(non_snake_case)]

use dioxus::prelude::*;
use lucide_dioxus::{ChevronDown, Circle, Ellipsis, Minus, Plus, RectangleHorizontal, X};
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
    #[serde(default)]
    paused: bool,
    fps: u32,
    elapsed_ms: u64,
    frames_captured: u64,
    frames_encoded: u64,
    frames_dropped: u64,
    zoom_active: bool,
    zoom_scale: f32,
    zoom_preset: String,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize, Clone)]
struct RecordingDone {
    output_path: String,
    format: String,
    frames_written: u64,
    backend: String,
    fps: u32,
    duration_s: f64,
    #[serde(default)]
    audio: bool,
    #[serde(default)]
    separate_media: bool,
    #[serde(default)]
    track_count: usize,
}

#[derive(Deserialize, Clone, Default)]
struct AudioDevice {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Clone, Default)]
struct AudioDeviceLists {
    #[serde(default)]
    outputs: Vec<AudioDevice>,
    #[serde(default)]
    inputs: Vec<AudioDevice>,
}

#[derive(Deserialize, Clone, Default)]
struct CameraDevice {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
struct CaptureTargetInfo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    primary: bool,
}

#[derive(Serialize)]
struct PathArgs {
    path: String,
}

/// Minimal ack for commands that only report success/failure in-band.
#[derive(Deserialize)]
struct Ack {
    ok: bool,
    error: Option<String>,
}

/// Optional device selector for the media commands.
#[derive(Serialize)]
struct DeviceArgs {
    device: Option<String>,
}

#[derive(Serialize)]
struct CameraBackgroundArgs {
    kind: String,
}

#[derive(Deserialize)]
struct StringResp {
    ok: bool,
    data: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct MeterArgs {
    enabled: bool,
    device: Option<String>,
}

#[derive(Serialize)]
struct CornerArgs {
    corner: String,
}

#[derive(Serialize)]
struct BubbleResizeArgs {
    delta: i32,
}

#[derive(Serialize)]
struct CapturePreviewArgs {
    id: String,
}

/// Paints a binary native source preview onto one picker card.
fn blit_capture_preview(canvas_id: &str, raw: &JsValue) -> bool {
    const HEADER: u32 = 8;
    let bytes = js_sys::Uint8Array::new(raw);
    if bytes.length() < HEADER {
        return false;
    }
    let read_u32 = |offset: u32| {
        u32::from_le_bytes([
            bytes.get_index(offset),
            bytes.get_index(offset + 1),
            bytes.get_index(offset + 2),
            bytes.get_index(offset + 3),
        ])
    };
    let width = read_u32(0);
    let height = read_u32(4);
    let Some(pixel_len) = width.checked_mul(height).and_then(|pixels| pixels.checked_mul(4)) else {
        return false;
    };
    if bytes.length() != HEADER + pixel_len {
        return false;
    }
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return false;
    };
    let Some(canvas) = document
        .get_element_by_id(canvas_id)
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return false;
    };
    canvas.set_width(width);
    canvas.set_height(height);
    let buffer: JsValue = bytes.buffer().into();
    let pixels = js_sys::Uint8ClampedArray::new_with_byte_offset_and_length(
        &buffer,
        bytes.byte_offset() + HEADER,
        pixel_len,
    );
    let Ok(image) = web_sys::ImageData::new_with_js_u8_clamped_array_and_sh(
        &pixels,
        width,
        height,
    ) else {
        return false;
    };
    let Ok(Some(context)) = canvas.get_context("2d") else {
        return false;
    };
    let Ok(context) = context.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
        return false;
    };
    if context.put_image_data(&image, 0.0, 0.0).is_ok() {
        canvas.set_class_name("loaded");
        true
    } else {
        false
    }
}

fn capture_preview_canvas_id(id: &str) -> String {
    let safe = id
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() { character } else { '-' })
        .collect::<String>();
    format!("capture-preview-{safe}")
}

#[derive(Deserialize)]
struct BubbleAppearance {
    circle: bool,
}

#[derive(Deserialize)]
struct BubbleAppearanceResp {
    ok: bool,
    data: Option<BubbleAppearance>,
}

#[derive(Serialize)]
struct CameraFrameArgs {
    after: Option<u64>,
}

/// Blits a binary camera IPC response directly onto the canvas. Returns the
/// capture sequence, or `None` for an empty/malformed response.
fn blit_camera_frame(raw: &JsValue) -> Option<u64> {
    const HEADER: u32 = 16;
    let bytes = js_sys::Uint8Array::new(raw);
    if bytes.length() < HEADER {
        return None;
    }
    let read_u32 = |offset: u32| {
        u32::from_le_bytes([
            bytes.get_index(offset),
            bytes.get_index(offset + 1),
            bytes.get_index(offset + 2),
            bytes.get_index(offset + 3),
        ])
    };
    let width = read_u32(0);
    let height = read_u32(4);
    let sequence = u64::from(read_u32(8)) | (u64::from(read_u32(12)) << 32);
    let pixel_len = width.checked_mul(height)?.checked_mul(4)?;
    if bytes.length() != HEADER.checked_add(pixel_len)? {
        return None;
    }
    let Some(window) = web_sys::window() else {
        return None;
    };
    let Some(document) = window.document() else {
        return None;
    };
    let canvas: web_sys::HtmlCanvasElement = match document
        .get_element_by_id("cam-preview")
        .and_then(|el| el.dyn_into().ok())
    {
        Some(c) => c,
        None => return None,
    };
    if canvas.width() != width || canvas.height() != height {
        canvas.set_width(width);
        canvas.set_height(height);
    }
    let buffer: JsValue = bytes.buffer().into();
    let pixels = js_sys::Uint8ClampedArray::new_with_byte_offset_and_length(
        &buffer,
        bytes.byte_offset() + HEADER,
        pixel_len,
    );
    let img = match web_sys::ImageData::new_with_js_u8_clamped_array_and_sh(&pixels, width, height)
    {
        Ok(d) => d,
        Err(_) => return None,
    };
    let ctx = match canvas.get_context("2d") {
        Ok(Some(v)) => v,
        _ => return None,
    };
    let ctx: web_sys::CanvasRenderingContext2d = match ctx.dyn_into() {
        Ok(c) => c,
        Err(_) => return None,
    };
    let _ = ctx.put_image_data(&img, 0.0, 0.0);
    Some(sequence)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StartArgs<'a> {
    format: &'a str,
    fps: &'a str,
    capture_target: Option<String>,
    mic: bool,
    system: bool,
    mic_device: Option<String>,
    system_device: Option<String>,
    voice_processing: &'a str,
    corner: String,
    separate_media: bool,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CountdownOverlayArgs {
    value: u64,
}

#[derive(Deserialize)]
struct CountdownState {
    value: u64,
    skipped: bool,
}

fn fmt_duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// The cam-bubble window loads the same bundle with a `#bubble` hash and
/// renders only the floating camera tile (no settings, no hooks shared).
fn window_hash_is(hash: &str) -> bool {
    web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .as_deref()
        == Some(hash)
}

fn is_bubble_window() -> bool {
    (|| {
        let loc = web_sys::window()?.location();
        if loc.hash().ok().as_deref() == Some("#bubble") {
            return Some(true);
        }
        Some(loc.search().ok().as_deref() == Some("?bubble"))
    })()
    .unwrap_or(false)
}

fn CountdownOverlay() -> Element {
    let mut countdown = use_signal(|| (3u64, 0u64));

    use_future(move || async move {
        if let Some(body) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.body())
        {
            let _ = body.set_attribute("style", "background: transparent; background-image: none;");
        }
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
        link { rel: "stylesheet", href: CSS }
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

fn RecordingControls() -> Element {
    let mut status = use_signal(StatusInfo::default);
    let mut control_busy = use_signal(|| false);
    let mut completed = use_signal(|| None::<bool>);

    use_future(move || async move {
        if let Some(body) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.body())
        {
            let _ = body.set_attribute("style", "background: transparent; background-image: none;");
        }
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                if info.recording && !status.read().recording {
                    completed.set(None);
                    control_busy.set(false);
                }
                status.set(info);
            }
            sleep_ms(150).await;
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
        let raw = invoke("stop_recording", JsValue::UNDEFINED).await;
        match serde_wasm_bindgen::from_value::<StopResp>(raw) {
            Ok(StopResp { ok: true, data: Some(_), .. }) => {
                completed.set(Some(true));
                sleep_ms(2500).await;
                let _ = invoke("hide_recording_controls", JsValue::UNDEFINED).await;
            }
            _ => {
                completed.set(Some(false));
                control_busy.set(false);
            }
        }
    };

    let current = status.read().clone();
    let completion = completed();
    rsx! {
        link { rel: "stylesheet", href: CSS }
        div { class: "floating-recording-shell",
            div {
                class: if completion.is_some() {
                    "floating-recording-pill completed"
                } else {
                    "floating-recording-pill"
                },
                "data-tauri-drag-region": true,
                if let Some(success) = completion {
                    div {
                        class: "floating-completion",
                        "data-tauri-drag-region": true,
                        span { class: if success { "completion-dot" } else { "completion-dot failed" } }
                        span {
                            {if success {
                                "Recording saved"
                            } else {
                                "Recording could not be saved"
                            }}
                        }
                    }
                    if !success {
                        button {
                            class: "floating-control-button",
                            onclick: move |_| async move {
                                let _ = invoke("hide_recording_controls", JsValue::UNDEFINED).await;
                            },
                            "Close"
                        }
                    }
                } else {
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
}

fn Bubble() -> Element {
    let mut live = use_signal(|| false);
    let mut circle = use_signal(|| true);
    let mut menu_open = use_signal(|| false);

    // Transparent window chrome: the tile floats bare on the screen.
    // Camera frames arrive via the backend preview while recording.
    use_future(move || async move {
        if let Some(window) = web_sys::window() {
            if let Some(document) = window.document() {
                if let Some(body) = document.body() {
                    let _ = body
                        .set_attribute("style", "background: transparent; background-image: none;");
                }
            }
        }
        let mut last_sequence = None;
        let mut idle_polls = 0u32;
        loop {
            let args = serde_wasm_bindgen::to_value(&CameraFrameArgs {
                after: last_sequence,
            })
            .unwrap();
            let raw = invoke("get_camera_frame", args).await;
            if let Some(sequence) = blit_camera_frame(&raw) {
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
        link { rel: "stylesheet", href: CSS }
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

pub fn App() -> Element {
    if is_bubble_window() {
        return rsx! { Bubble {} };
    }
    if window_hash_is("#countdown") {
        return rsx! { CountdownOverlay {} };
    }
    if window_hash_is("#controls") {
        return rsx! { RecordingControls {} };
    }
    let mut status = use_signal(StatusInfo::default);
    let mut done = use_signal(|| None::<RecordingDone>);
    let mut error = use_signal(|| String::new());
    let busy = use_signal(|| false);
    let mut format = use_signal(|| String::from("mp4"));
    let mut fps = use_signal(|| String::from("auto"));
    let mut capture_targets = use_signal(Vec::<CaptureTargetInfo>::new);
    let mut capture_target = use_signal(String::new);
    let mut source_picker_open = use_signal(|| false);
    let mut mic = use_signal(|| true);
    let mut system = use_signal(|| true);
    let mut voice_processing = use_signal(|| String::from("standard"));
    let mut separate_media = use_signal(|| false);
    let mut mic_devices = use_signal(Vec::<AudioDevice>::new);
    let mut sys_devices = use_signal(Vec::<AudioDevice>::new);
    // Empty string = Windows default endpoint.
    let mut mic_device = use_signal(String::new);
    let mut system_device = use_signal(String::new);
    let mut cam_devices = use_signal(Vec::<CameraDevice>::new);
    // Empty = camera off; "__default__" = first available camera.
    let mut camera_sel = use_signal(String::new);
    let camera_background = use_signal(|| String::from("none"));
    let camera_background_name = use_signal(String::new);
    let camera_background_busy = use_signal(|| false);
    let mut corner = use_signal(|| String::from("br"));
    let mut mic_level = use_signal(|| 0.0f32);
    let mut meter_state = use_signal(String::new);
    let mut meter_failed = use_signal(|| false);
    let mut bubble_state = use_signal(String::new);
    let mut bubble_failed = use_signal(|| false);
    // Last saved recording path, for the toast actions.
    let mut saved_path = use_signal(String::new);

    // Poll engine status twice a second.
    use_future(move || async move {
        loop {
            let raw = invoke("get_status", JsValue::UNDEFINED).await;
            if let Ok(info) = serde_wasm_bindgen::from_value::<StatusInfo>(raw) {
                if let Some(problem) = info.error.clone() {
                    error.set(format!("Recording pipeline failed: {problem}"));
                }
                status.set(info);
            }
            let completed_raw = invoke("take_completed_recording", JsValue::UNDEFINED).await;
            if let Ok(Some(info)) =
                serde_wasm_bindgen::from_value::<Option<RecordingDone>>(completed_raw)
            {
                let toast_path = info.output_path.clone();
                saved_path.set(toast_path.clone());
                done.set(Some(info));
                spawn(async move {
                    sleep_ms(6000).await;
                    if saved_path.read().as_str() == toast_path {
                        done.set(None);
                    }
                });
            }
            sleep_ms(500).await;
        }
    });

    // Refresh volatile display/window handles and titles while the app runs.
    use_future(move || async move {
        loop {
            let raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
            if let Ok(targets) =
                serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(raw)
            {
                let selected = capture_target.read().clone();
                if selected.is_empty() || !targets.iter().any(|target| target.id == selected) {
                    let default_id = targets
                        .iter()
                        .find(|target| target.kind == "display" && target.primary)
                        .or_else(|| targets.iter().find(|target| target.kind == "display"))
                        .map(|target| target.id.clone())
                        .unwrap_or_default();
                    capture_target.set(default_id);
                }
                capture_targets.set(targets);
            }
            sleep_ms(2500).await;
        }
    });

    // Load audio and camera endpoints once for their source pickers.
    use_future(move || async move {
        let raw = invoke("list_audio_devices", JsValue::UNDEFINED).await;
        if let Ok(lists) = serde_wasm_bindgen::from_value::<AudioDeviceLists>(raw) {
            mic_devices.set(lists.inputs);
            sys_devices.set(lists.outputs);
        }
        let raw = invoke("list_cameras", JsValue::UNDEFINED).await;
        if let Ok(cams) = serde_wasm_bindgen::from_value::<Vec<CameraDevice>>(raw) {
            cam_devices.set(cams);
        }
    });

    let open_source_picker = move |_| {
        source_picker_open.set(true);
        let targets = capture_targets
            .read()
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        spawn(async move {
            // Let Dioxus mount the canvases before native previews arrive.
            sleep_ms(60).await;
            for target in targets {
                if !source_picker_open() {
                    return;
                }
                let canvas_id = capture_preview_canvas_id(&target.id);
                let args = serde_wasm_bindgen::to_value(&CapturePreviewArgs {
                    id: target.id,
                })
                .unwrap();
                let raw = invoke("get_capture_target_preview", args).await;
                let _ = blit_capture_preview(&canvas_id, &raw);
            }
        });
    };

    // Mic level meter plus floating-bubble ownership: the bubble
    // follows camera selection (idle and recording alike) and the corner
    // picker repositions it. Keys: "" = hidden, else device-key + corner.
    use_future(move || async move {
        loop {
            let meter_enabled = *mic.read();
            let meter_device = mic_device.read().clone();
            let meter_want = format!("{}@{}", meter_enabled, meter_device);
            if meter_state.read().as_str() != meter_want {
                let args = serde_wasm_bindgen::to_value(&MeterArgs {
                    enabled: meter_enabled,
                    device: if meter_device.is_empty() {
                        None
                    } else {
                        Some(meter_device)
                    },
                })
                .unwrap();
                match serde_wasm_bindgen::from_value::<Ack>(
                    invoke("configure_mic_meter", args).await,
                ) {
                    Ok(ack) if ack.ok => {
                        if *meter_failed.read() {
                            error.set(String::new());
                            meter_failed.set(false);
                        }
                    }
                    Ok(ack) => {
                        error.set(
                            ack.error
                                .unwrap_or_else(|| String::from("microphone meter failed")),
                        );
                        meter_failed.set(true);
                    }
                    Err(_) => {
                        error.set(String::from("unexpected response from microphone meter"));
                        meter_failed.set(true);
                    }
                }
                meter_state.set(meter_want);
            }

            if meter_enabled {
                let raw = invoke("get_mic_level", JsValue::UNDEFINED).await;
                if let Ok(level) = serde_wasm_bindgen::from_value::<f32>(raw) {
                    mic_level.set(level.clamp(0.0, 1.0));
                }
            } else {
                mic_level.set(0.0);
            }

            let cam = camera_sel.read().clone();
            let place = corner.read().clone();
            // Stable key so device/corner changes are detected, including
            // "__default__" vs explicit IDs. Size is owned by the bubble.
            let want = if cam.is_empty() {
                String::new()
            } else {
                format!("{cam}@{place}")
            };
            if bubble_state.read().as_str() != want.as_str() {
                let mut problem = String::new();
                if want.is_empty() {
                    let _ = invoke("stop_camera_preview", JsValue::UNDEFINED).await;
                    let _ = invoke("hide_bubble_window", JsValue::UNDEFINED).await;
                } else {
                    let dev = if cam == "__default__" {
                        None
                    } else {
                        Some(cam)
                    };
                    let args = serde_wasm_bindgen::to_value(&DeviceArgs { device: dev }).unwrap();
                    match serde_wasm_bindgen::from_value::<Ack>(
                        invoke("start_camera_preview", args).await,
                    ) {
                        Ok(ack) if ack.ok => {}
                        Ok(ack) => {
                            problem = ack
                                .error
                                .unwrap_or_else(|| String::from("camera preview failed"));
                        }
                        Err(_) => {
                            problem = String::from("unexpected response from engine");
                        }
                    }
                    if problem.is_empty() {
                        let args =
                            serde_wasm_bindgen::to_value(&CornerArgs { corner: place }).unwrap();
                        match serde_wasm_bindgen::from_value::<Ack>(
                            invoke("show_bubble_window", args).await,
                        ) {
                            Ok(ack) if ack.ok => {}
                            Ok(ack) => {
                                problem = ack
                                    .error
                                    .unwrap_or_else(|| String::from("camera bubble failed"))
                            }
                            Err(_) => {
                                problem = String::from("unexpected response from engine");
                            }
                        }
                    }
                }
                if problem.is_empty() {
                    // Clear only our own earlier bubble failure, never
                    // someone else's error.
                    if *bubble_failed.read() {
                        error.set(String::new());
                        bubble_failed.set(false);
                    }
                } else {
                    error.set(problem);
                    bubble_failed.set(true);
                }
                bubble_state.set(want);
            }
            sleep_ms(150).await;
        }
    });

    let start = move |_| {
        to_owned![
            busy,
            error,
            done,
            format,
            fps,
            capture_target,
            mic,
            system,
            mic_device,
            system_device,
            voice_processing,
            corner,
            separate_media,
            saved_path
        ];
        async move {
            busy.set(true);
            error.set(String::new());
            done.set(None);
            saved_path.set(String::new());
            'countdown: for value in (1..=3).rev() {
                let overlay_args = serde_wasm_bindgen::to_value(&CountdownOverlayArgs {
                    value,
                })
                .unwrap();
                let overlay_raw = invoke("show_countdown_overlay", overlay_args).await;
                match serde_wasm_bindgen::from_value::<Ack>(overlay_raw) {
                    Ok(ack) if ack.ok => {}
                    Ok(ack) => {
                        error.set(
                            ack.error
                                .unwrap_or_else(|| String::from("could not show countdown")),
                        );
                        busy.set(false);
                        return;
                    }
                    Err(_) => {
                        error.set(String::from("unexpected countdown response"));
                        busy.set(false);
                        return;
                    }
                }
                for _ in 0..10 {
                    sleep_ms(100).await;
                    let raw = invoke("get_countdown_state", JsValue::UNDEFINED).await;
                    let skipped = serde_wasm_bindgen::from_value::<CountdownState>(raw)
                        .map(|state| state.skipped)
                        .unwrap_or(false);
                    if skipped {
                        break 'countdown;
                    }
                }
            }
            let _ = invoke("hide_countdown_overlay", JsValue::UNDEFINED).await;
            // Let the overlay paint away before native capture begins.
            sleep_ms(100).await;
            let mic_sel = mic_device.read().clone();
            let sys_sel = system_device.read().clone();
            let voice_mode = voice_processing.read().clone();
            let args = serde_wasm_bindgen::to_value(&StartArgs {
                format: &format.read().clone(),
                fps: &fps.read().clone(),
                capture_target: if capture_target.read().is_empty() {
                    None
                } else {
                    Some(capture_target.read().clone())
                },
                mic: *mic.read(),
                system: *system.read(),
                mic_device: if mic_sel.is_empty() {
                    None
                } else {
                    Some(mic_sel)
                },
                system_device: if sys_sel.is_empty() {
                    None
                } else {
                    Some(sys_sel)
                },
                voice_processing: &voice_mode,
                corner: corner.read().clone(),
                separate_media: *separate_media.read(),
            })
            .unwrap();
            let raw = invoke("start_recording", args).await;
            match serde_wasm_bindgen::from_value::<StartResp>(raw) {
                Ok(res) if res.ok => {}
                Ok(res) => error.set(res.error.unwrap_or_else(|| String::from("failed to start"))),
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
            busy.set(false);
        }
    };

    let toggle_pause = move |_| {
        to_owned![busy, error, status];
        async move {
            busy.set(true);
            error.set(String::new());
            let command = if status.read().paused {
                "resume_recording"
            } else {
                "pause_recording"
            };
            match serde_wasm_bindgen::from_value::<Ack>(
                invoke(command, JsValue::UNDEFINED).await,
            ) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(ack.error.unwrap_or_else(|| String::from("recording control failed"))),
                Err(_) => error.set(String::from("unexpected recording control response")),
            }
            busy.set(false);
        }
    };

    let stop = move |_| {
        to_owned![busy, error];
        async move {
            busy.set(true);
            error.set(String::new());
            let raw = invoke("stop_recording", JsValue::UNDEFINED).await;
            match serde_wasm_bindgen::from_value::<StopResp>(raw) {
                Ok(StopResp { ok: true, .. }) => {}
                Ok(StopResp {
                    ok: false,
                    error: Some(msg),
                    ..
                }) => error.set(msg),
                _ => error.set(String::from("unexpected response from engine")),
            }
            busy.set(false);
        }
    };

    // Toast actions: open the file / reveal it in Explorer.
    let open_file = move |_| {
        to_owned![saved_path, error];
        async move {
            let args = serde_wasm_bindgen::to_value(&PathArgs {
                path: saved_path.read().clone(),
            })
            .unwrap();
            let raw = invoke("open_recording", args).await;
            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("could not open file")),
                ),
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
        }
    };
    let reveal_file = move |_| {
        to_owned![saved_path, error];
        async move {
            let args = serde_wasm_bindgen::to_value(&PathArgs {
                path: saved_path.read().clone(),
            })
            .unwrap();
            let raw = invoke("reveal_recording", args).await;
            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("could not open folder")),
                ),
                Err(_) => error.set(String::from("unexpected response from engine")),
            }
        }
    };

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

    let recording = status.read().recording;
    let paused = status.read().paused;
    let recording_fps = status.read().fps;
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
                    span { class: "eyebrow", "Screen recorder" }
                    h1 { "Kelios" span { class: "dot", "." } }
                }
                span {
                    class: if recording { "badge live" } else { "badge" },
                    {if paused {
                        String::from("PAUSED")
                    } else if recording {
                        format!("REC · {recording_fps} FPS")
                    } else {
                        String::from("IDLE")
                    }}
                }
            }

            section {
                class: if recording { "hero live" } else { "hero" },
                div {
                    class: "hero-text",
                    if paused {
                        h2 { "Recording paused" }
                    } else if recording {
                        h2 { "Recording in progress" }
                    } else {
                        h2 { "Ready to record" }
                    }
                    p { class: "hero-sub",
                        {if paused {
                            format!("Paused at {elapsed}")
                        } else if recording {
                            format!("Capturing your screen · {elapsed} elapsed")
                        } else {
                            String::from("Capture your screen, audio, camera, and cursor-focused zoom.")
                        }}
                    }
                }
                div {
                    class: "actions",
                    button {
                        class: if recording { "primary hidden" } else { "primary" },
                        disabled: busy() || recording || capture_target.read().is_empty(),
                        onclick: start,
                        "Start recording"
                    }
                    button {
                        class: if recording { "secondary" } else { "secondary hidden" },
                        disabled: busy() || !recording,
                        onclick: toggle_pause,
                        {if paused { "Resume recording" } else { "Pause recording" }}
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
                span { class: "hint-title", "Keyboard shortcuts" }
                "During recording: "
                b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "Shift+F8" } " → 4×. "
                "Press the active shortcut again to reset zoom. Auto uses your display refresh rate."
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

            section {
                class: "settings-panel",
                div {
                    class: "panel-heading",
                    h3 { "Recording" }
                    p { "Capture source, video format, frame rate, and zoom behavior" }
                }
            div {
                class: "format-row capture-target-row",
                div {
                    class: "setting-copy",
                    span { class: "format-label", "Capture target" }
                    span { class: "setting-note", "Display or application window" }
                }
                div {
                    class: "capture-target-controls",
                    button {
                        class: "source-picker-trigger",
                        disabled: busy() || recording,
                        onclick: open_source_picker,
                        span { class: "source-picker-trigger-copy",
                            b {
                                {capture_targets.read().iter()
                                    .find(|target| target.id == *capture_target.read())
                                    .map(|target| target.name.clone())
                                    .unwrap_or_else(|| String::from("Choose a source"))}
                            }
                            small { "Click to see displays and windows" }
                        }
                        ChevronDown {
                            class: "source-picker-chevron",
                            size: 16,
                            stroke_width: 2
                        }
                    }
                }
            }

            if source_picker_open() {
                div {
                    class: "source-picker-backdrop",
                    onclick: move |_| source_picker_open.set(false),
                    div {
                        class: "source-picker-dialog",
                        onclick: move |event| event.stop_propagation(),
                        div { class: "source-picker-header",
                            div {
                                h3 { "Choose what to record" }
                                p { "Select a display or an application window" }
                            }
                            button {
                                class: "source-picker-close",
                                aria_label: "Close source picker",
                                onclick: move |_| source_picker_open.set(false),
                                X { class: "source-picker-close-icon", size: 16, stroke_width: 2 }
                            }
                        }
                        div { class: "source-picker-grid",
                            for target in capture_targets.read().iter() {
                                button {
                                    key: "{target.id}",
                                    class: if target.id == *capture_target.read() {
                                        "source-card selected"
                                    } else {
                                        "source-card"
                                    },
                                    onclick: {
                                        let id = target.id.clone();
                                        move |_| {
                                            capture_target.set(id.clone());
                                            source_picker_open.set(false);
                                        }
                                    },
                                    div { class: "source-card-preview",
                                        canvas {
                                            id: capture_preview_canvas_id(&target.id),
                                            width: "320",
                                            height: "180"
                                        }
                                        span { class: "source-card-loading", "Loading preview…" }
                                    }
                                    span { class: "source-card-name", "{target.name}" }
                                    span { class: "source-card-meta",
                                        {if target.kind == "display" {
                                            format!("Display · {}×{}", target.width, target.height)
                                        } else {
                                            String::from("Application window")
                                        }}
                                    }
                                }
                            }
                        }
                    }
                }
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
                class: "format-row separate-media-row",
                div {
                    class: "setting-copy",
                    span { class: "format-label", "Save separate media tracks" }
                    span {
                        class: "setting-note setting-note-wrap",
                        "Off saves one finished video. On saves screen, camera, microphone, and system audio as separate synchronized files."
                    }
                }
                div {
                    class: "segmented",
                    button {
                        class: if *separate_media.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| separate_media.set(true),
                        "On"
                    }
                    button {
                        class: if !*separate_media.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| separate_media.set(false),
                        "Off"
                    }
                }
            }

            }

            section {
                class: "settings-panel",
                div {
                    class: "panel-heading",
                    h3 { "Audio" }
                    p { "Microphone and system sound sources" }
                }

            div {
                class: "format-row",
                span { class: "format-label", "Microphone" }
                div {
                    class: "segmented",
                    button {
                        class: if *mic.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| mic.set(true),
                        "On"
                    }
                    button {
                        class: if !*mic.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| mic.set(false),
                        "Off"
                    }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "Mic source" }
                div {
                    class: "picker-wrap",
                    select {
                        class: "picker",
                        disabled: busy() || recording,
                        onchange: move |e| mic_device.set(e.value()),
                        option { value: "", selected: mic_device.read().is_empty(), "System default" }
                        for d in mic_devices.read().iter() {
                            option {
                                value: "{d.id}",
                                selected: *mic_device.read() == d.id,
                                "{d.name}"
                            }
                        }
                    }
                    ChevronDown { class: "picker-chevron", size: 14, stroke_width: 2 }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "Mic level" }
                div { class: "meter",
                    for i in 0..12u32 {
                        span {
                            class: if *mic_level.read() * 12.0 > i as f32 {
                                if i >= 9 { "seg-on hot" } else { "seg-on" }
                            } else {
                                ""
                            }
                        }
                    }
                }
            }

            div {
                class: "format-row voice-processing-row",
                div {
                    class: "setting-copy",
                    span { class: "format-label", "Voice processing" }
                    span {
                        class: "setting-note setting-note-wrap",
                        {match voice_processing.read().as_str() {
                            "off" => "Raw microphone audio without processing.",
                            "studio" => "AI noise removal, automatic leveling, speech EQ, and compression.",
                            _ => "AI noise removal and automatic voice leveling.",
                        }}
                    }
                }
                div {
                    class: "segmented voice-processing-options",
                    button {
                        class: if voice_processing.read().as_str() == "off" { "seg active" } else { "seg" },
                        disabled: busy() || recording || !*mic.read(),
                        onclick: move |_| voice_processing.set(String::from("off")),
                        "Off"
                    }
                    button {
                        class: if voice_processing.read().as_str() == "standard" { "seg active" } else { "seg" },
                        disabled: busy() || recording || !*mic.read(),
                        onclick: move |_| voice_processing.set(String::from("standard")),
                        "Standard"
                    }
                    button {
                        class: if voice_processing.read().as_str() == "studio" { "seg active" } else { "seg" },
                        disabled: busy() || recording || !*mic.read(),
                        onclick: move |_| voice_processing.set(String::from("studio")),
                        "Studio"
                    }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "System audio" }
                div {
                    class: "segmented",
                    button {
                        class: if *system.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| system.set(true),
                        "On"
                    }
                    button {
                        class: if !*system.read() { "seg active" } else { "seg" },
                        disabled: busy() || recording,
                        onclick: move |_| system.set(false),
                        "Off"
                    }
                }
            }

            div {
                class: "format-row",
                span { class: "format-label", "System audio source" }
                div {
                    class: "picker-wrap",
                    select {
                        class: "picker",
                        disabled: busy() || recording,
                        onchange: move |e| system_device.set(e.value()),
                        option { value: "", selected: system_device.read().is_empty(), "System default" }
                        for d in sys_devices.read().iter() {
                            option {
                                value: "{d.id}",
                                selected: *system_device.read() == d.id,
                                "{d.name}"
                            }
                        }
                    }
                    ChevronDown { class: "picker-chevron", size: 14, stroke_width: 2 }
                }
            }

            }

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
                        title: "Dismiss",
                        aria_label: "Dismiss recording saved notification",
                        onclick: move |_| done.set(None),
                        X { class: "toast-close-icon", size: 15, stroke_width: 3 }
                    }
                    b { if info.separate_media { "Recording project saved" } else { "Recording saved" } }
                    div { class: "done-row",
                        {if info.separate_media { "Folder: " } else { "File: " }}
                        span { class: "mono", "{info.output_path}" }
                    }
                    div { class: "done-row",
                        "Duration: {info.duration_s:.1}s · {info.frames_written} frames · {info.backend} · {info.fps} fps · .{info.format}"
                        {if info.audio { " · with audio" } else { "" }}
                        {if info.separate_media { format!(" · {} tracks", info.track_count) } else { String::new() }}
                    }
                    div { class: "toast-actions",
                        button {
                            class: "toast-btn",
                            onclick: open_file,
                            {if info.separate_media { "Open folder" } else { "Open file" }}
                        }
                        button {
                            class: "toast-btn",
                            onclick: reveal_file,
                            "Show folder"
                        }
                    }
                }
            }
        }
    }
}
