#![allow(non_snake_case)]

use dioxus::prelude::*;
use kelios_project::{
    AssetKind, AudioWaveform, EditOperation, ProjectManifest, TimelineClip, TrackKind,
};
use lucide_dioxus::{
    ArrowLeft, AudioLines, Camera, Captions, ChevronDown, Circle, CircleQuestionMark, Clapperboard,
    Ellipsis, FastForward, Image, Maximize2, Mic, MicOff, Minus, Monitor, Pause, Pencil, Play,
    Plus, RectangleHorizontal, Redo2, Rewind, Scissors, Settings, Sparkles, Trash, Undo2, Video,
    Volume2, VolumeX, X,
};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

// Emit the stylesheet into the generated document head. A head stylesheet is
// loaded before the WebView paints the Dioxus tree, preventing a flash of
// unstyled controls during application startup.
static CSS: Asset = asset!(
    "/assets/styles.css",
    AssetOptions::css().with_static_head(true)
);

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "__TAURI__", "core"])]
    async fn invoke(cmd: &str, args: JsValue) -> JsValue;

    #[wasm_bindgen(
        js_namespace = ["window", "__TAURI__", "core"],
        js_name = convertFileSrc
    )]
    fn convert_file_src(path: &str) -> String;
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

/// Resolves on the browser's next paint so visual playback indicators can
/// track media without forcing the complete Dioxus editor tree to re-render.
async fn next_animation_frame() {
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if let Some(window) = web_sys::window() {
            let _ = window.request_animation_frame(&resolve);
        } else {
            let _ = resolve.call0(&JsValue::NULL);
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
    gain: f32,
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
    let Some(pixel_len) = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
    else {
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
    let Ok(image) = web_sys::ImageData::new_with_js_u8_clamped_array_and_sh(&pixels, width, height)
    else {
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
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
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

/// Blits a binary RGBA IPC response directly onto a canvas. Returns the frame
/// sequence, or `None` for an empty/malformed response.
fn blit_rgba_frame(raw: &JsValue, canvas_id: &str) -> Option<u64> {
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
        .get_element_by_id(canvas_id)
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
    mic_gain: f32,
    system_gain: f32,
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
    error: Option<String>,
}

#[derive(Deserialize)]
struct EditorSessionInfo {
    output_path: String,
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct EditorAssetPath {
    asset_id: String,
    path: String,
    #[serde(default)]
    thumbnail_path: Option<String>,
}

#[derive(Deserialize)]
struct EditorEditResp {
    ok: bool,
    data: Option<EditorEditResult>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct EditorEditResult {
    project: ProjectManifest,
    can_undo: bool,
    can_redo: bool,
}

#[derive(Deserialize)]
struct EditorHistoryState {
    can_undo: bool,
    can_redo: bool,
}

#[derive(Deserialize)]
struct EditorRenameResp {
    ok: bool,
    data: Option<EditorSessionInfo>,
    error: Option<String>,
}

#[derive(Serialize)]
struct EditorRenameArgs {
    name: String,
}

#[derive(Serialize)]
struct EditorEditArgs {
    operation: EditOperation,
}

#[derive(Serialize)]
struct WorkspaceArgs {
    editor: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
struct EditorRecordingEntry {
    path: String,
    name: String,
    thumbnail_path: Option<String>,
    duration_s: Option<f64>,
    track_count: usize,
    size_bytes: u64,
}

#[derive(Clone, PartialEq)]
struct PendingRecordingDeletion {
    path: String,
    name: String,
}

#[derive(Clone, PartialEq)]
struct EditorPreviewAudio {
    key: String,
    source: String,
    timeline_start: f64,
    timeline_end: f64,
    source_start: f64,
    volume: f64,
    muted: bool,
}

#[derive(Clone, PartialEq)]
struct EditorPreviewVideo {
    clip_id: String,
    source: String,
    timeline_start: f64,
    timeline_end: f64,
    source_start: f64,
    duration: f64,
    project_duration: f64,
    style: String,
    active: bool,
    has_next: bool,
}

#[derive(Clone, PartialEq)]
struct TimelineClipDrag {
    clip_id: String,
    element_id: String,
    pointer_id: i32,
    pointer_start_x: f64,
    original_start_ticks: u64,
    proposed_start_ticks: u64,
    duration_ticks: u64,
    ripple: bool,
    committing: bool,
}

#[derive(Deserialize)]
struct EditorRecordingListResp {
    ok: bool,
    data: Option<Vec<EditorRecordingEntry>>,
    error: Option<String>,
}

async fn load_editor_recording(path: String) -> Result<EditorSessionInfo, String> {
    let args = serde_wasm_bindgen::to_value(&PathArgs { path })
        .map_err(|_| String::from("Could not prepare the project path."))?;
    match serde_wasm_bindgen::from_value::<Ack>(invoke("open_editor_recording", args).await) {
        Ok(response) if response.ok => {}
        Ok(response) => {
            return Err(response
                .error
                .unwrap_or_else(|| String::from("Could not open recording.")));
        }
        Err(_) => return Err(String::from("Unexpected editor response.")),
    }

    serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
        invoke("get_editor_session", JsValue::UNDEFINED).await,
    )
    .ok()
    .flatten()
    .ok_or_else(|| String::from("The project opened but its timeline could not be loaded."))
}

async fn delete_editor_recording_path(path: String) -> Result<(), String> {
    let args = serde_wasm_bindgen::to_value(&PathArgs { path })
        .map_err(|_| String::from("Could not prepare the recording path."))?;
    match serde_wasm_bindgen::from_value::<Ack>(invoke("delete_editor_recording", args).await) {
        Ok(response) if response.ok => Ok(()),
        Ok(response) => Err(response
            .error
            .unwrap_or_else(|| String::from("Could not delete the recording."))),
        Err(_) => Err(String::from("Unexpected recording deletion response.")),
    }
}

fn submit_editor_rename(
    name: String,
    mut project_name: Signal<String>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut recordings: Signal<Vec<EditorRecordingEntry>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    let name = name.trim().to_owned();
    let current_name = session
        .read()
        .as_ref()
        .map(|current| current.project.project_id.clone())
        .unwrap_or_default();
    if name == current_name {
        project_name.set(current_name);
        return;
    }
    busy.set(true);
    spawn(async move {
        let args = match serde_wasm_bindgen::to_value(&EditorRenameArgs { name }) {
            Ok(args) => args,
            Err(_) => {
                project_name.set(current_name);
                error.set(String::from("Could not prepare the new project name."));
                busy.set(false);
                return;
            }
        };
        match serde_wasm_bindgen::from_value::<EditorRenameResp>(
            invoke("rename_editor_project", args).await,
        ) {
            Ok(EditorRenameResp {
                ok: true,
                data: Some(next),
                ..
            }) => {
                project_name.set(next.project.project_id.clone());
                session.set(Some(next));
                can_undo.set(false);
                can_redo.set(false);
                error.set(String::new());
                if let Ok(EditorRecordingListResp {
                    ok: true,
                    data: Some(entries),
                    ..
                }) = serde_wasm_bindgen::from_value::<EditorRecordingListResp>(
                    invoke("list_editor_recordings", JsValue::UNDEFINED).await,
                ) {
                    recordings.set(entries);
                }
            }
            Ok(response) => {
                project_name.set(current_name);
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not rename the project.")),
                );
            }
            Err(_) => {
                project_name.set(current_name);
                error.set(String::from("Unexpected project rename response."));
            }
        }
        busy.set(false);
    });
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

fn fmt_media_duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn fmt_file_size(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * MIB;
    if bytes as f64 >= GIB {
        format!("{:.1} GB", bytes as f64 / GIB)
    } else {
        format!("{:.1} MB", bytes as f64 / MIB)
    }
}

fn displayed_audio_level(amplitude: f32) -> f32 {
    if amplitude <= 0.000_001 {
        0.0
    } else {
        ((20.0 * amplitude.clamp(0.000_001, 1.0).log10() + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

fn fmt_timeline_ticks(ticks: u64, ticks_per_second: u32) -> String {
    if ticks_per_second == 0 {
        return String::from("00:00");
    }
    let total_seconds = ticks / ticks_per_second as u64;
    format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60)
}

const TIMELINE_ZOOM_LEVELS: [f64; 13] = [
    1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0, 1_024.0, 2_048.0, 4_096.0,
];

fn nice_timeline_interval(raw_seconds: f64) -> f64 {
    let raw_seconds = raw_seconds.max(0.001);
    let magnitude = 10.0f64.powf(raw_seconds.log10().floor());
    let normalized = raw_seconds / magnitude;
    let step = if normalized <= 1.0 {
        1.0
    } else if normalized <= 2.0 {
        2.0
    } else if normalized <= 5.0 {
        5.0
    } else {
        10.0
    };
    (step * magnitude).max(0.001)
}

fn fmt_timeline_time(seconds: f64, show_milliseconds: bool) -> String {
    let total_milliseconds = (seconds.max(0.0) * 1_000.0).round() as u64;
    let total_seconds = total_milliseconds / 1_000;
    let hours = total_seconds / 3_600;
    let minutes = total_seconds / 60 % 60;
    let seconds = total_seconds % 60;
    if show_milliseconds {
        let milliseconds = total_milliseconds % 1_000;
        if hours > 0 {
            format!("{hours:02}:{minutes:02}:{seconds:02}.{milliseconds:03}")
        } else {
            format!("{minutes:02}:{seconds:02}.{milliseconds:03}")
        }
    } else if hours > 0 {
        format!("{hours:02}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

fn snap_timeline_seconds(
    seconds: f64,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> f64 {
    if frame_rate_numerator == 0 || frame_rate_denominator == 0 {
        return (seconds * 1_000.0).round() / 1_000.0;
    }
    let frames_per_second = frame_rate_numerator as f64 / frame_rate_denominator as f64;
    ((seconds * frames_per_second).round() / frames_per_second).clamp(0.0, duration_seconds)
}

fn timeline_track_class(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Screen => "screen",
        TrackKind::Camera => "camera",
        TrackKind::Microphone => "microphone",
        TrackKind::SystemAudio => "system-audio",
        TrackKind::Captions => "captions",
        TrackKind::SoundEffects => "sound-effects",
        TrackKind::Stickers => "stickers",
        TrackKind::GeneratedVoice => "generated-voice",
    }
}

fn waveform_svg_path(
    waveform: &AudioWaveform,
    clip: &TimelineClip,
    ticks_per_second: u32,
) -> String {
    use std::fmt::Write as _;

    if waveform.peaks.is_empty() || waveform.points_per_second == 0 || ticks_per_second == 0 {
        return String::new();
    }
    let start = (clip.source_start_ticks as u128 * waveform.points_per_second as u128
        / ticks_per_second as u128) as usize;
    let requested_end = ((clip.source_start_ticks + clip.duration_ticks) as u128
        * waveform.points_per_second as u128
        / ticks_per_second as u128) as usize;
    let start = start.min(waveform.peaks.len() - 1);
    let end = requested_end.max(start + 1).min(waveform.peaks.len());
    let visible = &waveform.peaks[start..end];
    const MAX_DRAW_POINTS: usize = 900;
    let bucket_size = visible.len().div_ceil(MAX_DRAW_POINTS).max(1);
    let mut display = Vec::with_capacity(visible.len().div_ceil(bucket_size));
    for bucket in visible.chunks(bucket_size) {
        let minimum = bucket.iter().map(|peak| peak.0).min().unwrap_or(0);
        let maximum = bucket.iter().map(|peak| peak.1).max().unwrap_or(0);
        display.push((minimum, maximum));
    }
    if display.is_empty() {
        return String::new();
    }

    let x_scale = if display.len() > 1 {
        1000.0 / (display.len() - 1) as f32
    } else {
        0.0
    };
    let y = |sample: i16| 50.0 - sample as f32 / i16::MAX as f32 * 46.0;
    let mut path = String::with_capacity(display.len() * 26);
    for (index, (_, maximum)) in display.iter().enumerate() {
        let command = if index == 0 { 'M' } else { 'L' };
        let _ = write!(
            path,
            "{command}{:.2},{:.2}",
            index as f32 * x_scale,
            y(*maximum)
        );
    }
    for (index, (minimum, _)) in display.iter().enumerate().rev() {
        let _ = write!(path, "L{:.2},{:.2}", index as f32 * x_scale, y(*minimum));
    }
    path.push('Z');
    path
}

fn submit_editor_edit(
    operation: EditOperation,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation }).unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("apply_editor_edit", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not apply the edit.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

fn submit_editor_drag_edit(
    operation: EditOperation,
    mut dragging: Signal<Option<TimelineClipDrag>>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        dragging.set(None);
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation }).unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("apply_editor_edit", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not move the clip.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        // Clear the visual drop state only after the confirmed project has
        // replaced the old one, preventing an old-position frame on release.
        dragging.set(None);
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

async fn refresh_editor_history_state(mut can_undo: Signal<bool>, mut can_redo: Signal<bool>) {
    if let Ok(history) = serde_wasm_bindgen::from_value::<EditorHistoryState>(
        invoke("get_editor_history_state", JsValue::UNDEFINED).await,
    ) {
        can_undo.set(history.can_undo);
        can_redo.set(history.can_redo);
    }
}

fn submit_editor_history_action(
    command: &'static str,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    mut selected_clip: Signal<String>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke(command, JsValue::UNDEFINED).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                let selected_exists = result.project.tracks.iter().any(|track| {
                    track
                        .clips
                        .iter()
                        .any(|clip| clip.id == *selected_clip.read())
                });
                if !selected_exists {
                    selected_clip.set(String::new());
                }
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(response.error.unwrap_or_else(|| {
                format!(
                    "Could not {} the edit.",
                    command.trim_end_matches("_editor_edit")
                )
            })),
            Err(_) => error.set(String::from("Unexpected editor history response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

#[component]
fn EditorPreview(
    project: ProjectManifest,
    selected_clip: String,
    asset_paths: Vec<EditorAssetPath>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let mut playing = playing;
    let mut playhead_seconds = playhead_seconds;
    let mut active_video_slot = use_signal(|| true);
    let playback_clock = playing;
    let mut playback_playhead = playhead_seconds;
    let playback_video_slot = active_video_slot;
    use_future(move || async move {
        loop {
            if playback_clock() {
                next_animation_frame().await;
                if let Some(timeline) = sync_editor_playhead_position() {
                    if let Some(next_timeline) =
                        advance_editor_visual_boundary(timeline, playback_video_slot)
                    {
                        playback_playhead.set(next_timeline);
                    } else {
                        sync_editor_preview_video(timeline);
                    }
                }
            } else {
                sleep_ms(50).await;
            }
        }
    });
    let _ = selected_clip;
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let timeline_seconds = playhead_seconds().clamp(0.0, project.duration_seconds());
    let timeline_ticks = (timeline_seconds * ticks_per_second).round() as u64;
    let visual_track = project
        .tracks
        .iter()
        .find(|track| {
            track.kind == TrackKind::Screen
                && track.clips.iter().any(|clip| {
                    project.assets.iter().any(|asset| {
                        asset.id == clip.asset_id
                            && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                    })
                })
        })
        .or_else(|| {
            project.tracks.iter().find(|track| {
                track.clips.iter().any(|clip| {
                    project.assets.iter().any(|asset| {
                        asset.id == clip.asset_id
                            && matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                    })
                })
            })
        });
    let mut visual_clips = visual_track
        .map(|track| track.clips.iter().collect::<Vec<_>>())
        .unwrap_or_default();
    visual_clips.sort_by_key(|clip| clip.timeline_start_ticks);
    let preview_clip = visual_clips
        .iter()
        .copied()
        .find(|clip| {
            timeline_ticks >= clip.timeline_start_ticks
                && timeline_ticks
                    < clip
                        .timeline_start_ticks
                        .saturating_add(clip.duration_ticks)
        })
        .or_else(|| {
            (timeline_ticks >= project.duration_ticks)
                .then(|| visual_clips.last().copied())
                .flatten()
        });
    let preview_seek = preview_clip.and_then(|clip| {
        let asset = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)?;
        let path = asset_paths
            .iter()
            .find(|location| location.asset_id == asset.id)
            .map(|location| location.path.as_str())?;
        Some((
            clip.id.clone(),
            convert_file_src(path),
            clip.timeline_start_ticks as f64 / ticks_per_second,
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks) as f64
                / ticks_per_second,
            clip.source_start_ticks as f64 / ticks_per_second,
        ))
    });
    use_effect(move || {
        let timeline = playhead_seconds();
        let Some((clip_id, source, timeline_start, timeline_end, source_start)) =
            preview_seek.as_ref()
        else {
            return;
        };
        let Some(media) = editor_preview_media() else {
            return;
        };
        if media.get_attribute("data-clip-id").as_deref() != Some(clip_id.as_str())
            || media.get_attribute("src").as_deref() != Some(source.as_str())
        {
            return;
        }
        let desired_source =
            *source_start + timeline.clamp(*timeline_start, *timeline_end) - *timeline_start;
        if (media.current_time() - desired_source).abs() > 0.08 {
            media.set_current_time(desired_source.max(0.0));
        }
        if playing() && media.paused() && !media.ended() {
            let _ = media.play();
        }
    });
    let Some(clip) = preview_clip else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "No visual track is available for preview." }
            }
        };
    };
    let next_visual_clip = visual_clips
        .iter()
        .position(|candidate| candidate.id == clip.id)
        .and_then(|index| visual_clips.get(index + 1))
        .copied();
    let has_next_visual_clip = next_visual_clip.is_some();
    let Some(asset) = project
        .assets
        .iter()
        .find(|asset| asset.id == clip.asset_id)
    else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media is unavailable." }
            }
        };
    };
    let Some(path) = asset_paths
        .iter()
        .find(|location| location.asset_id == asset.id)
        .map(|location| location.path.as_str())
    else {
        return rsx! {
            section { class: "editor-preview editor-preview-empty",
                p { "The selected media path is unavailable." }
            }
        };
    };
    let source = convert_file_src(path);
    let visual = clip.visual;
    let media_style = format!(
        "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform: translate({:.2}%, {:.2}%) scale({:.3});",
        visual.crop_top as f64 / 100.0,
        visual.crop_right as f64 / 100.0,
        visual.crop_bottom as f64 / 100.0,
        visual.crop_left as f64 / 100.0,
        visual.opacity_milli as f64 / 1_000.0,
        visual.position_x_milli as f64 / 10.0,
        visual.position_y_milli as f64 / 10.0,
        visual.scale_milli as f64 / 1_000.0,
    );
    let clip_timeline_start = clip.timeline_start_ticks as f64 / ticks_per_second;
    let clip_timeline_end = clip
        .timeline_start_ticks
        .saturating_add(clip.duration_ticks) as f64
        / ticks_per_second;
    let clip_source_start = clip.source_start_ticks as f64 / ticks_per_second;
    let project_duration = project.duration_seconds();
    let next_video_preview = next_visual_clip.and_then(|next_clip| {
        let next_asset = project
            .assets
            .iter()
            .find(|asset| asset.id == next_clip.asset_id && asset.kind == AssetKind::Video)?;
        let next_path = asset_paths
            .iter()
            .find(|location| location.asset_id == next_asset.id)
            .map(|location| location.path.as_str())?;
        let next_visual = next_clip.visual;
        Some((
            next_clip.id.clone(),
            convert_file_src(next_path),
            next_clip.source_start_ticks as f64 / ticks_per_second,
            next_clip.duration_ticks as f64 / ticks_per_second,
            format!(
                "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                next_visual.crop_top as f64 / 100.0,
                next_visual.crop_right as f64 / 100.0,
                next_visual.crop_bottom as f64 / 100.0,
                next_visual.crop_left as f64 / 100.0,
                next_visual.opacity_milli as f64 / 1_000.0,
                next_visual.position_x_milli as f64 / 10.0,
                next_visual.position_y_milli as f64 / 10.0,
                next_visual.scale_milli as f64 / 1_000.0,
            ),
        ))
    });
    let current_video = EditorPreviewVideo {
        clip_id: clip.id.clone(),
        source: source.clone(),
        timeline_start: clip_timeline_start,
        timeline_end: clip_timeline_end,
        source_start: clip_source_start,
        duration: clip_timeline_end - clip_timeline_start,
        project_duration,
        style: media_style.clone(),
        active: true,
        has_next: has_next_visual_clip,
    };
    let next_video = next_video_preview.map(|(clip_id, source, source_start, duration, style)| {
        EditorPreviewVideo {
            clip_id,
            source,
            timeline_start: clip_timeline_end,
            timeline_end: clip_timeline_end + duration,
            source_start,
            duration,
            project_duration,
            style,
            active: false,
            has_next: false,
        }
    });
    let (slot_a, slot_b) = if active_video_slot() {
        (Some(current_video), next_video)
    } else {
        (next_video, Some(current_video))
    };
    let camera_preview = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Camera)
        .and_then(|track| {
            track
                .clips
                .iter()
                .find(|camera_clip| {
                    timeline_ticks >= camera_clip.timeline_start_ticks
                        && timeline_ticks
                            < camera_clip
                                .timeline_start_ticks
                                .saturating_add(camera_clip.duration_ticks)
                })
                .or_else(|| track.clips.last())
        })
        .and_then(|camera_clip| {
            let camera_asset = project.assets.iter().find(|asset| {
                asset.id == camera_clip.asset_id && asset.kind == AssetKind::Video
            })?;
            let camera_path = asset_paths
                .iter()
                .find(|location| location.asset_id == camera_asset.id)
                .map(|location| location.path.as_str())?;
            let visual = camera_clip.visual;
            Some((
                camera_clip.id.clone(),
                convert_file_src(camera_path),
                camera_clip.timeline_start_ticks as f64 / ticks_per_second,
                camera_clip
                    .timeline_start_ticks
                    .saturating_add(camera_clip.duration_ticks) as f64
                    / ticks_per_second,
                camera_clip.source_start_ticks as f64 / ticks_per_second,
                format!(
                    "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                    visual.crop_top as f64 / 100.0,
                    visual.crop_right as f64 / 100.0,
                    visual.crop_bottom as f64 / 100.0,
                    visual.crop_left as f64 / 100.0,
                    visual.opacity_milli as f64 / 1_000.0,
                    visual.position_x_milli as f64 / 10.0,
                    visual.position_y_milli as f64 / 10.0,
                    visual.scale_milli as f64 / 1_000.0,
                ),
            ))
        });
    let mut audio_previews = Vec::new();
    for track in &project.tracks {
        if !matches!(track.kind, TrackKind::Microphone | TrackKind::SystemAudio) {
            continue;
        }
        for audio_clip in &track.clips {
            let Some(audio_asset) = project
                .assets
                .iter()
                .find(|asset| asset.id == audio_clip.asset_id && asset.kind == AssetKind::Audio)
            else {
                continue;
            };
            let Some(audio_path) = asset_paths
                .iter()
                .find(|location| location.asset_id == audio_asset.id)
                .map(|location| location.path.as_str())
            else {
                continue;
            };
            audio_previews.push(EditorPreviewAudio {
                key: audio_clip.id.clone(),
                source: convert_file_src(audio_path),
                timeline_start: audio_clip.timeline_start_ticks as f64 / ticks_per_second,
                timeline_end: audio_clip
                    .timeline_start_ticks
                    .saturating_add(audio_clip.duration_ticks) as f64
                    / ticks_per_second,
                source_start: audio_clip.source_start_ticks as f64 / ticks_per_second,
                volume: f64::from(audio_clip.audio.gain_milli) / 1_000.0,
                muted: track.muted || audio_clip.audio.muted,
            });
        }
    }

    rsx! {
        section { class: "editor-preview",
            div { class: "editor-preview-stage",
                if asset.kind == AssetKind::Image {
                    img {
                        class: "editor-preview-media",
                        src: "{source}",
                        style: "{media_style}",
                        alt: "Selected visual clip"
                    }
                } else {
                    EditorVideoSlot {
                        slot_id: "editor-video-slot-a",
                        video: slot_a,
                        playing,
                        playhead_seconds,
                        active_video_slot
                    }
                    EditorVideoSlot {
                        slot_id: "editor-video-slot-b",
                        video: slot_b,
                        playing,
                        playhead_seconds,
                        active_video_slot
                    }
                    if let Some((camera_id, camera_source, camera_timeline_start, camera_timeline_end, camera_source_start, camera_style)) = camera_preview {
                        video {
                            key: "{camera_id}",
                            id: "editor-preview-camera",
                            class: "editor-preview-camera",
                            src: "{camera_source}",
                            style: "{camera_style}",
                            preload: "auto",
                            muted: true,
                            "data-timeline-start": "{camera_timeline_start}",
                            "data-timeline-end": "{camera_timeline_end}",
                            "data-source-start": "{camera_source_start}",
                            "data-playback-enabled": if playing() { "true" } else { "false" },
                            onloadedmetadata: move |_| {
                                if let Some(camera) = editor_preview_camera() {
                                    let timeline = playhead_seconds()
                                        .clamp(camera_timeline_start, camera_timeline_end);
                                    camera.set_current_time(
                                        camera_source_start + timeline - camera_timeline_start,
                                    );
                                    if playing() {
                                        let _ = camera.play();
                                    }
                                    position_editor_camera_overlay();
                                }
                            }
                        }
                    }
                }
                canvas {
                    id: "editor-preview-freeze-frame",
                    class: "editor-preview-freeze-frame",
                    width: "1",
                    height: "1",
                    aria_hidden: "true"
                }
            }
            for audio in audio_previews {
                audio {
                    key: "{audio.key}",
                    class: "editor-preview-audio",
                    src: "{audio.source}",
                    preload: "auto",
                    "data-timeline-start": "{audio.timeline_start}",
                    "data-timeline-end": "{audio.timeline_end}",
                    "data-source-start": "{audio.source_start}",
                    "data-volume": "{audio.volume}",
                    "data-muted": if audio.muted { "true" } else { "false" },
                    "data-active": "false"
                }
            }
        }
    }
}

#[component]
fn EditorVideoSlot(
    slot_id: String,
    video: Option<EditorPreviewVideo>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    active_video_slot: Signal<bool>,
) -> Element {
    let mut playing = playing;
    let mut playhead_seconds = playhead_seconds;
    let mut active_video_slot = active_video_slot;
    let Some(video) = video else {
        return rsx! {
            video {
                id: "{slot_id}",
                class: "editor-preview-media editor-preview-media-buffered",
                preload: "auto",
                muted: true,
                "data-editor-video-active": "false",
                "data-ready": "false"
            }
        };
    };
    let metadata_slot = slot_id.clone();
    let canplay_slot = slot_id.clone();
    let seeked_slot = slot_id.clone();
    let update_slot = slot_id.clone();
    let play_slot = slot_id.clone();
    let pause_slot = slot_id.clone();
    let ended_slot = slot_id.clone();

    rsx! {
        video {
            id: "{slot_id}",
            class: if video.active { "editor-preview-media" } else { "editor-preview-media editor-preview-media-buffered" },
            src: "{video.source}",
            style: "{video.style}",
            preload: "auto",
            muted: true,
            "data-clip-id": "{video.clip_id}",
            "data-timeline-start": "{video.timeline_start}",
            "data-timeline-end": "{video.timeline_end}",
            "data-source-start": "{video.source_start}",
            "data-duration": "{video.duration}",
            "data-project-duration": "{video.project_duration}",
            "data-editor-video-active": if video.active { "true" } else { "false" },
            "data-ready": if video.active { "true" } else { "false" },
            "data-has-next": if video.has_next { "true" } else { "false" },
            onloadedmetadata: move |_| {
                if let Some(media) = editor_preview_slot_media(&metadata_slot) {
                    let timeline_start = editor_media_number(&media, "data-timeline-start");
                    let timeline_end = editor_media_number(&media, "data-timeline-end");
                    let source_start = editor_media_number(&media, "data-source-start");
                    let active = media.get_attribute("data-editor-video-active").as_deref()
                        == Some("true");
                    let timeline = if active {
                        playhead_seconds().clamp(timeline_start, timeline_end)
                    } else {
                        timeline_start
                    };
                    let _ = media.set_attribute("data-ready", "false");
                    media.set_current_time(source_start + timeline - timeline_start);
                    if active {
                        sync_editor_preview_audio(timeline, playing(), !playing());
                        position_editor_camera_overlay();
                        if playing() {
                            let _ = media.play();
                        }
                    }
                }
            },
            oncanplay: move |_| {
                if let Some(media) = editor_preview_slot_media(&canplay_slot) {
                    let _ = media.set_attribute("data-ready", "true");
                }
            },
            onseeked: move |_| {
                if let Some(media) = editor_preview_slot_media(&seeked_slot) {
                    let _ = media.set_attribute("data-ready", "true");
                }
            },
            ontimeupdate: move |_| {
                if let Some(media) = editor_preview_slot_media(&update_slot) {
                    if media.get_attribute("data-editor-video-active").as_deref() == Some("true")
                        && playing()
                        && editor_preview_master_audio().is_none()
                    {
                        let timeline = editor_media_timeline_seconds(&media);
                        if let Some(next_timeline) = advance_editor_visual_boundary(
                            timeline,
                            active_video_slot,
                        ) {
                            playhead_seconds.set(next_timeline);
                            sync_editor_preview_audio(next_timeline, true, false);
                        } else {
                            playhead_seconds.set(timeline);
                            sync_editor_preview_audio(timeline, true, false);
                        }
                    }
                }
            },
            onplay: move |_| {
                if let Some(media) = editor_preview_slot_media(&play_slot) {
                    if media.get_attribute("data-editor-video-active").as_deref() == Some("true") {
                        playing.set(true);
                        sync_editor_preview_audio(
                            editor_media_timeline_seconds(&media),
                            true,
                            false,
                        );
                    }
                }
            },
            onpause: move |_| {
                if let Some(media) = editor_preview_slot_media(&pause_slot) {
                    if media.get_attribute("data-editor-video-active").as_deref() == Some("true") {
                        sync_editor_preview_audio(
                            editor_media_timeline_seconds(&media),
                            playing(),
                            false,
                        );
                    }
                }
            },
            onended: move |_| {
                if let Some(media) = editor_preview_slot_media(&ended_slot) {
                    if media.get_attribute("data-editor-video-active").as_deref() != Some("true") {
                        return;
                    }
                    let timeline_end = editor_media_number(&media, "data-timeline-end");
                    if media.get_attribute("data-has-next").as_deref() == Some("true") {
                        let timeline = editor_playback_timeline_seconds()
                            .unwrap_or(timeline_end)
                            .max(timeline_end);
                        if let Some(next_timeline) = advance_editor_visual_boundary(
                            timeline,
                            active_video_slot,
                        ) {
                            playhead_seconds.set(next_timeline);
                        }
                    } else {
                        playhead_seconds.set(timeline_end);
                        playing.set(false);
                        if let Some(camera) = editor_preview_camera() {
                            let _ = camera.set_attribute("data-playback-enabled", "false");
                            let _ = camera.pause();
                        }
                        sync_editor_preview_audio(timeline_end, false, false);
                    }
                }
            }
        }
    }
}

fn editor_preview_slot_media(slot_id: &str) -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(slot_id)?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

fn editor_preview_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

fn editor_preview_next_media() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .query_selector("[data-editor-video-active=\"false\"][src]")
        .ok()??
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

fn editor_preview_camera() -> Option<web_sys::HtmlMediaElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-preview-camera")?
        .dyn_into::<web_sys::HtmlMediaElement>()
        .ok()
}

fn position_editor_camera_overlay() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(stage) = document
        .query_selector(".editor-preview-stage")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    else {
        return;
    };
    let Some(screen) =
        editor_preview_media().and_then(|media| media.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return;
    };
    let stage_width = f64::from(stage.client_width());
    let stage_height = f64::from(stage.client_height());
    let video_width = f64::from(screen.video_width());
    let video_height = f64::from(screen.video_height());
    if stage_width <= 0.0 || stage_height <= 0.0 || video_width <= 0.0 || video_height <= 0.0 {
        return;
    }
    let video_aspect = video_width / video_height;
    let stage_aspect = stage_width / stage_height;
    let (content_width, content_height) = if stage_aspect > video_aspect {
        (stage_height * video_aspect, stage_height)
    } else {
        (stage_width, stage_width / video_aspect)
    };
    let inset_x = ((stage_width - content_width) / 2.0).max(0.0);
    let inset_y = ((stage_height - content_height) / 2.0).max(0.0);
    let camera_width = (content_width * 0.24)
        .clamp(120.0_f64.min(content_width * 0.4), 320.0)
        .min(content_width * 0.4);
    let camera_max_height = content_height * 0.34;
    let _ = stage.set_attribute(
        "style",
        &format!(
            "--preview-inset-x: {inset_x:.2}px; --preview-inset-y: {inset_y:.2}px; --preview-camera-width: {camera_width:.2}px; --preview-camera-max-height: {camera_max_height:.2}px;"
        ),
    );
}

fn freeze_editor_preview_frame() {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(video) = document
        .query_selector("[data-editor-video-active=\"true\"]")
        .ok()
        .flatten()
        .and_then(|element| element.dyn_into::<web_sys::HtmlVideoElement>().ok())
    else {
        return;
    };
    if video.video_width() == 0 || video.video_height() == 0 {
        return;
    }
    let Some(canvas) = document
        .get_element_by_id("editor-preview-freeze-frame")
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    canvas.set_width(video.video_width());
    canvas.set_height(video.video_height());
    let Ok(Some(context)) = canvas.get_context("2d") else {
        return;
    };
    let Ok(context) = context.dyn_into::<web_sys::CanvasRenderingContext2d>() else {
        return;
    };
    if context
        .draw_image_with_html_video_element(&video, 0.0, 0.0)
        .is_err()
    {
        return;
    }
    if let Some(style) = video.get_attribute("style") {
        let _ = canvas.set_attribute("style", &style);
    }
    canvas.set_class_name("editor-preview-freeze-frame visible");
    let _ = canvas.set_attribute("data-release-frames", "2");
}

fn release_editor_preview_frame(media: &web_sys::HtmlMediaElement) {
    if media
        .get_attribute("class")
        .is_some_and(|classes| classes.contains("editor-preview-media-buffered"))
        || media.ready_state() < 2
    {
        return;
    }
    let Some(canvas) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return;
    };
    if canvas.class_name() != "editor-preview-freeze-frame visible" {
        return;
    }
    let remaining = canvas
        .get_attribute("data-release-frames")
        .and_then(|value| value.parse::<u8>().ok())
        .unwrap_or(0);
    if remaining == 0 {
        canvas.set_class_name("editor-preview-freeze-frame");
        let _ = canvas.remove_attribute("style");
    } else {
        let _ = canvas.set_attribute("data-release-frames", &(remaining - 1).to_string());
    }
}

fn editor_preview_master_audio() -> Option<web_sys::HtmlMediaElement> {
    let document = web_sys::window()?.document()?;
    let elements = document.query_selector_all(".editor-preview-audio").ok()?;
    let mut fallback = None;
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        if audio.get_attribute("data-muted").as_deref() == Some("true")
            || audio.get_attribute("data-active").as_deref() != Some("true")
        {
            continue;
        }
        if !audio.paused() && !audio.ended() {
            return Some(audio);
        }
        if fallback.is_none() {
            fallback = Some(audio);
        }
    }
    fallback
}

fn editor_audio_timeline_seconds(audio: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(audio, "data-timeline-start");
    let timeline_end = editor_media_number(audio, "data-timeline-end");
    let source_start = editor_media_number(audio, "data-source-start");
    (timeline_start + (audio.current_time() - source_start).max(0.0))
        .clamp(timeline_start, timeline_end)
}

fn editor_playback_timeline_seconds() -> Option<f64> {
    editor_preview_master_audio()
        .map(|audio| editor_audio_timeline_seconds(&audio))
        .or_else(|| editor_preview_media().map(|media| editor_media_timeline_seconds(&media)))
}

fn advance_editor_visual_boundary(
    timeline_seconds: f64,
    mut active_video_slot: Signal<bool>,
) -> Option<f64> {
    let media = editor_preview_media()?;
    let next = editor_preview_next_media()?;
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_end {
        return None;
    }

    let next_duration = editor_media_number(&next, "data-duration");
    let overshoot = (timeline_seconds - timeline_end).clamp(0.0, next_duration.max(0.0));
    let next_source_start = editor_media_number(&next, "data-source-start");
    let desired_source = next_source_start + overshoot;
    if (next.current_time() - desired_source).abs() > 0.035 {
        let _ = next.set_attribute("data-ready", "false");
        let _ = next.remove_attribute("data-handoff");
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-buffered",
        );
        next.set_current_time(desired_source);
        return None;
    }
    if next.get_attribute("data-ready").as_deref() != Some("true") || next.ready_state() < 2 {
        return None;
    }

    if next.get_attribute("data-handoff").as_deref() != Some("primed") {
        // `visibility: hidden` videos are not reliably painted by WebView2 even when
        // HAVE_CURRENT_DATA is reported. Composite one decoded frame underneath the
        // outgoing clip first, then promote it on the next animation frame.
        let _ = next.play();
        let _ = next.set_attribute(
            "class",
            "editor-preview-media editor-preview-media-underlay",
        );
        let _ = next.set_attribute("data-handoff", "primed");
        return None;
    }

    // Audio is deliberately untouched here: visual cuts must never restart the
    // continuous clock.
    freeze_editor_preview_frame();
    let _ = next.remove_attribute("data-handoff");
    let _ = next.set_attribute("class", "editor-preview-media");
    let _ = media.set_attribute(
        "class",
        "editor-preview-media editor-preview-media-buffered",
    );
    let _ = media.set_attribute("data-editor-video-active", "false");
    let _ = next.set_attribute("data-editor-video-active", "true");
    active_video_slot.set(!active_video_slot());
    Some(timeline_seconds)
}

fn sync_editor_preview_video(timeline_seconds: f64) {
    position_editor_camera_overlay();
    sync_editor_preview_camera(timeline_seconds);
    let Some(media) = editor_preview_media() else {
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds < timeline_start || timeline_seconds >= timeline_end {
        media.set_playback_rate(1.0);
        return;
    }
    release_editor_preview_frame(&media);

    let video_timeline = editor_media_timeline_seconds(&media);
    let drift = timeline_seconds - video_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(source_start + (timeline_seconds - timeline_start));
        media.set_playback_rate(1.0);
    } else {
        // Correct small decoder drift gradually. The audio clock is never rate-shifted,
        // so cut boundaries cannot create an audible pitch change or crack.
        media.set_playback_rate((1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
}

fn sync_editor_preview_camera(timeline_seconds: f64) {
    let Some(camera) = editor_preview_camera() else {
        return;
    };
    let timeline_start = editor_media_number(&camera, "data-timeline-start");
    let timeline_end = editor_media_number(&camera, "data-timeline-end");
    if camera.get_attribute("data-playback-enabled").as_deref() != Some("true")
        || timeline_seconds < timeline_start
        || timeline_seconds >= timeline_end
    {
        let _ = camera.pause();
        return;
    }
    let camera_timeline = editor_media_timeline_seconds(&camera);
    let drift = timeline_seconds - camera_timeline;
    if drift.abs() > 0.25 {
        let source_start = editor_media_number(&camera, "data-source-start");
        camera.set_current_time(source_start + timeline_seconds - timeline_start);
        camera.set_playback_rate(1.0);
    } else {
        camera.set_playback_rate((1.0 + drift * 0.12).clamp(0.98, 1.02));
    }
    if camera.paused() && !camera.ended() {
        let _ = camera.play();
    }
}

fn editor_media_number(media: &web_sys::HtmlMediaElement, name: &str) -> f64 {
    media
        .get_attribute(name)
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(0.0)
}

fn editor_media_timeline_seconds(media: &web_sys::HtmlMediaElement) -> f64 {
    let timeline_start = editor_media_number(media, "data-timeline-start");
    let timeline_end = editor_media_number(media, "data-timeline-end");
    let source_start = editor_media_number(media, "data-source-start");
    (timeline_start + (media.current_time() - source_start).max(0.0))
        .clamp(timeline_start, timeline_end)
}

fn seek_editor_media_to_timeline(timeline_seconds: f64, playing: bool) {
    let Some(media) = editor_preview_media() else {
        sync_editor_preview_audio(timeline_seconds, playing, true);
        return;
    };
    let timeline_start = editor_media_number(&media, "data-timeline-start");
    let timeline_end = editor_media_number(&media, "data-timeline-end");
    if timeline_seconds >= timeline_start && timeline_seconds <= timeline_end {
        let source_start = editor_media_number(&media, "data-source-start");
        media.set_current_time(source_start + (timeline_seconds - timeline_start));
    }
    if let Some(camera) = editor_preview_camera() {
        let camera_start = editor_media_number(&camera, "data-timeline-start");
        let camera_end = editor_media_number(&camera, "data-timeline-end");
        if timeline_seconds >= camera_start && timeline_seconds <= camera_end {
            let source_start = editor_media_number(&camera, "data-source-start");
            camera.set_current_time(source_start + timeline_seconds - camera_start);
            if playing && camera.paused() && !camera.ended() {
                let _ = camera.play();
            }
        } else {
            let _ = camera.pause();
        }
    }
    sync_editor_preview_audio(timeline_seconds, playing, true);
}

fn sync_editor_preview_audio(timeline_seconds: f64, playing: bool, force_seek: bool) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(elements) = document.query_selector_all(".editor-preview-audio") else {
        return;
    };
    for index in 0..elements.length() {
        let Some(audio) = elements
            .item(index)
            .and_then(|node| node.dyn_into::<web_sys::HtmlMediaElement>().ok())
        else {
            continue;
        };
        let number = |name: &str| {
            audio
                .get_attribute(name)
                .and_then(|value| value.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let timeline_start = number("data-timeline-start");
        let timeline_end = number("data-timeline-end");
        let volume = number("data-volume").clamp(0.0, 1.0);
        let muted = audio
            .get_attribute("data-muted")
            .is_some_and(|value| value == "true");
        audio.set_volume(volume);
        audio.set_muted(muted);
        let active = timeline_seconds >= timeline_start && timeline_seconds < timeline_end;
        let _ = audio.set_attribute("data-active", if active { "true" } else { "false" });
        if !active {
            audio.set_playback_rate(1.0);
            let _ = audio.pause();
            continue;
        }
        let desired_time = number("data-source-start") + (timeline_seconds - timeline_start);
        if force_seek {
            audio.set_current_time(desired_time.max(0.0));
        }
        audio.set_playback_rate(1.0);
        audio.set_volume(number("data-volume").clamp(0.0, 1.0));
        audio.set_muted(audio.get_attribute("data-muted").as_deref() == Some("true"));
        if playing {
            if audio.paused() && !audio.ended() {
                let _ = audio.play();
            }
        } else {
            let _ = audio.pause();
        }
    }
}

fn toggle_editor_preview(mut playing: Signal<bool>, mut playhead_seconds: Signal<f64>) {
    if playing() {
        let media = editor_preview_media();
        let timeline_seconds =
            editor_playback_timeline_seconds().unwrap_or_else(|| playhead_seconds());
        playhead_seconds.set(timeline_seconds);
        playing.set(false);
        if let Some(media) = media {
            let _ = media.pause();
        }
        if let Some(next) = editor_preview_next_media() {
            let _ = next.pause();
        }
        if let Some(camera) = editor_preview_camera() {
            let _ = camera.set_attribute("data-playback-enabled", "false");
            let _ = camera.pause();
        }
        if let Some(canvas) = web_sys::window()
            .and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-preview-freeze-frame"))
        {
            canvas.set_class_name("editor-preview-freeze-frame");
            let _ = canvas.remove_attribute("style");
        }
        sync_editor_preview_audio(timeline_seconds, false, false);
        return;
    }

    let Some(media) = editor_preview_media() else {
        playhead_seconds.set(0.0);
        playing.set(true);
        sync_editor_preview_audio(0.0, true, true);
        return;
    };
    playing.set(true);
    let timeline_seconds = editor_media_timeline_seconds(&media);
    let project_duration = editor_media_number(&media, "data-project-duration");
    if project_duration > 0.0 && timeline_seconds >= project_duration - 0.001 {
        playhead_seconds.set(0.0);
        seek_editor_media_to_timeline(0.0, true);
        return;
    }
    sync_editor_preview_audio(timeline_seconds, true, true);
    if let Some(camera) = editor_preview_camera() {
        let _ = camera.set_attribute("data-playback-enabled", "true");
    }
    sync_editor_preview_camera(timeline_seconds);
    let _ = media.play();
}

fn seek_editor_preview(
    seconds: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: Signal<bool>,
) {
    let target = (playhead_seconds() + seconds).clamp(0.0, duration_seconds);
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing());
}

fn sync_editor_playhead_position() -> Option<f64> {
    let media = editor_preview_media()?;
    let duration = editor_media_number(&media, "data-project-duration");
    if duration <= 0.0 {
        return None;
    }
    let timeline_seconds = editor_playback_timeline_seconds()?;
    let position = (timeline_seconds * 100.0 / duration).clamp(0.0, 100.0);
    if let Some(timeline) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("editor-timeline"))
    {
        let _ = timeline.set_attribute("style", &format!("--playhead-position: {position:.5}%;"));
    }
    Some(timeline_seconds)
}

fn editor_timeline_pointer_fraction(element_x: f64) -> Option<f64> {
    let width = editor_timeline_ruler()?.client_width() as f64;
    (width > 0.0).then(|| (element_x / width).clamp(0.0, 1.0))
}

fn editor_timeline_ruler() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-timeline-ruler")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

fn editor_timeline_scroll() -> Option<web_sys::HtmlElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("editor-timeline-scroll")?
        .dyn_into::<web_sys::HtmlElement>()
        .ok()
}

fn sync_editor_timeline_scroll_metrics(
    mut scroll_left: Signal<f64>,
    mut viewport_width: Signal<f64>,
    mut scroll_width: Signal<f64>,
) {
    let Some(scroll) = editor_timeline_scroll() else {
        return;
    };
    scroll_left.set(f64::from(scroll.scroll_left()));
    viewport_width.set(f64::from(scroll.client_width()).max(1.0));
    scroll_width.set(f64::from(scroll.scroll_width()).max(1.0));
}

fn timeline_clip_element_id(clip_id: &str) -> String {
    let safe = clip_id
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '-'
            }
        })
        .collect::<String>();
    format!("timeline-clip-{safe}")
}

fn timeline_drag_positions(
    project: &ProjectManifest,
    drag: Option<&TimelineClipDrag>,
) -> std::collections::HashMap<String, u64> {
    let mut positions = std::collections::HashMap::new();
    let Some(drag) = drag.filter(|drag| drag.ripple) else {
        return positions;
    };
    let Some(track) = project
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(|clip| clip.id == drag.clip_id))
    else {
        return positions;
    };
    let Some(moved) = track.clips.iter().find(|clip| clip.id == drag.clip_id) else {
        return positions;
    };

    let mut ordered = track
        .clips
        .iter()
        .filter(|clip| clip.id != drag.clip_id)
        .collect::<Vec<_>>();
    ordered.sort_by_key(|clip| clip.timeline_start_ticks);
    let insert_at = ordered
        .iter()
        .position(|clip| {
            drag.proposed_start_ticks
                < clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks / 2)
        })
        .unwrap_or(ordered.len());
    ordered.insert(insert_at, moved);

    let mut cursor = 0u64;
    for clip in ordered {
        positions.insert(clip.id.clone(), cursor);
        cursor = cursor.saturating_add(clip.duration_ticks);
    }
    positions
}

fn finish_timeline_clip_drag(
    mut dragging: Signal<Option<TimelineClipDrag>>,
    commit: bool,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) {
    let Some(mut drag) = dragging.read().clone() else {
        return;
    };
    if drag.committing {
        return;
    }
    let should_commit = commit && drag.proposed_start_ticks != drag.original_start_ticks;
    if should_commit {
        drag.committing = true;
        dragging.set(Some(drag.clone()));
    } else {
        dragging.set(None);
    }
    if let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(&drag.element_id))
        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = element.release_pointer_capture(drag.pointer_id);
    }
    if !should_commit {
        return;
    }
    let delta = i128::from(drag.proposed_start_ticks) - i128::from(drag.original_start_ticks);
    submit_editor_drag_edit(
        EditOperation::Move {
            clip_id: drag.clip_id,
            delta_ticks: delta.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
        },
        dragging,
        session,
        busy,
        error,
        can_undo,
        can_redo,
    );
}

fn set_editor_timeline_zoom(
    mut zoom_index: Signal<usize>,
    next_index: usize,
    playhead_fraction: f64,
    scroll_left: Signal<f64>,
    viewport_width: Signal<f64>,
    scroll_width: Signal<f64>,
) {
    if next_index == zoom_index() || next_index >= TIMELINE_ZOOM_LEVELS.len() {
        return;
    }
    zoom_index.set(next_index);
    spawn(async move {
        next_animation_frame().await;
        if let Some(scroll) = editor_timeline_scroll() {
            let target = editor_timeline_ruler()
                .map(|ruler| {
                    f64::from(ruler.offset_left())
                        + f64::from(ruler.client_width()) * playhead_fraction.clamp(0.0, 1.0)
                        - f64::from(scroll.client_width()) / 2.0
                })
                .unwrap_or(0.0);
            scroll.set_scroll_left(target.max(0.0).round() as i32);
        }
        sync_editor_timeline_scroll_metrics(scroll_left, viewport_width, scroll_width);
    });
}

fn seek_editor_preview_to_fraction(
    fraction: f64,
    duration_seconds: f64,
    mut playhead_seconds: Signal<f64>,
    playing: bool,
) {
    let target = duration_seconds * fraction.clamp(0.0, 1.0);
    playhead_seconds.set(target);
    seek_editor_media_to_timeline(target, playing);
}

fn timeline_track_icon(kind: TrackKind, muted: bool) -> Element {
    match kind {
        TrackKind::Screen => rsx! { Monitor { size: 18, stroke_width: 2 } },
        TrackKind::Camera => rsx! { Camera { size: 18, stroke_width: 2 } },
        TrackKind::Microphone if muted => rsx! { MicOff { size: 18, stroke_width: 2 } },
        TrackKind::Microphone => rsx! { Mic { size: 18, stroke_width: 2 } },
        TrackKind::SystemAudio if muted => rsx! { VolumeX { size: 18, stroke_width: 2 } },
        TrackKind::SystemAudio => rsx! { Volume2 { size: 18, stroke_width: 2 } },
        TrackKind::Captions => rsx! { Captions { size: 18, stroke_width: 2 } },
        TrackKind::SoundEffects => rsx! { Sparkles { size: 18, stroke_width: 2 } },
        TrackKind::Stickers => rsx! { Image { size: 18, stroke_width: 2 } },
        TrackKind::GeneratedVoice => rsx! { AudioLines { size: 18, stroke_width: 2 } },
    }
}

fn finish_editor_scrub(
    mut scrubbing: Signal<bool>,
    mut resume_after_scrub: Signal<bool>,
    pointer_id: Option<i32>,
) {
    if !scrubbing() {
        return;
    }
    scrubbing.set(false);
    if let (Some(ruler), Some(pointer_id)) = (editor_timeline_ruler(), pointer_id) {
        let _ = ruler.release_pointer_capture(pointer_id);
    }
    let should_resume = resume_after_scrub();
    resume_after_scrub.set(false);
    if should_resume {
        if let Some(media) = editor_preview_media() {
            let _ = media.play();
        }
    }
}

#[component]
fn TimelineView(
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
    selected_clip: String,
    on_select: EventHandler<String>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip_signal: Signal<String>,
    on_notice: EventHandler<String>,
) -> Element {
    let playing = playing;
    let playhead_seconds = playhead_seconds;
    let mut scrubbing = use_signal(|| false);
    let mut resume_after_scrub = use_signal(|| false);
    let mut dragging_clip = use_signal(|| None::<TimelineClipDrag>);
    let zoom_index = use_signal(|| 0usize);
    let timeline_scroll_left = use_signal(|| 0.0f64);
    let timeline_viewport_width = use_signal(|| 820.0f64);
    let timeline_scroll_width = use_signal(|| 820.0f64);
    use_future(move || async move {
        next_animation_frame().await;
        sync_editor_timeline_scroll_metrics(
            timeline_scroll_left,
            timeline_viewport_width,
            timeline_scroll_width,
        );
    });
    let ticks_per_second = project.timebase.ticks_per_second;
    let frame_rate_numerator = project.frame_rate.numerator;
    let frame_rate_denominator = project.frame_rate.denominator;
    let duration = project.duration_ticks.max(1);
    let duration_seconds = duration as f64 / f64::from(ticks_per_second.max(1));
    let current_seconds = playhead_seconds().clamp(0.0, duration_seconds);
    let playhead_percent = if duration_seconds > 0.0 {
        current_seconds * 100.0 / duration_seconds
    } else {
        0.0
    };
    let snapped_playhead_seconds = snap_timeline_seconds(
        current_seconds,
        duration_seconds,
        frame_rate_numerator,
        frame_rate_denominator,
    );
    let snapped_playhead_ticks = (snapped_playhead_seconds * f64::from(ticks_per_second.max(1)))
        .round()
        .clamp(0.0, duration as f64) as u64;
    let split_target = project
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .find(|clip| clip.id == selected_clip);
    let can_split = split_target.is_some_and(|clip| {
        snapped_playhead_ticks > clip.timeline_start_ticks
            && snapped_playhead_ticks
                < clip
                    .timeline_start_ticks
                    .saturating_add(clip.duration_ticks)
    });
    let split_clip_id = split_target.map(|clip| clip.id.clone()).unwrap_or_default();
    let can_delete_selected = project
        .tracks
        .iter()
        .any(|track| track.clips.iter().any(|clip| clip.id == selected_clip));
    let delete_clip_id = selected_clip.clone();
    let drag_snapshot = dragging_clip.read().clone();
    let drag_positions = timeline_drag_positions(&project, drag_snapshot.as_ref());
    let zoom = TIMELINE_ZOOM_LEVELS[zoom_index().min(TIMELINE_ZOOM_LEVELS.len() - 1)];
    let timeline_width_percent = zoom * 100.0;
    let viewport_pixels = timeline_viewport_width().max(320.0);
    const TIMELINE_FIXED_RAILS: f64 = 96.0;
    let content_viewport_pixels = (viewport_pixels - TIMELINE_FIXED_RAILS).max(1.0);
    let content_pixels =
        (timeline_scroll_width() - TIMELINE_FIXED_RAILS).max(content_viewport_pixels * zoom);
    let visible_start_seconds =
        (timeline_scroll_left() / content_pixels * duration_seconds).clamp(0.0, duration_seconds);
    let visible_end_seconds = ((timeline_scroll_left() + content_viewport_pixels) / content_pixels
        * duration_seconds)
        .clamp(visible_start_seconds, duration_seconds);
    let ruler_interval = nice_timeline_interval(duration_seconds * 90.0 / content_pixels);
    let first_tick = ((visible_start_seconds / ruler_interval).floor() as i64 - 1).max(0) as u64;
    let last_tick = ((visible_end_seconds / ruler_interval).ceil() as u64 + 1)
        .min((duration_seconds / ruler_interval).ceil() as u64);
    let show_milliseconds = ruler_interval < 1.0;
    let mut ruler_ticks = Vec::with_capacity((last_tick.saturating_sub(first_tick) + 1) as usize);
    for tick in first_tick..=last_tick {
        let seconds = (tick as f64 * ruler_interval).min(duration_seconds);
        let left = seconds * 100.0 / duration_seconds.max(f64::EPSILON);
        let class = if left <= f64::EPSILON {
            "timeline-ruler-tick start"
        } else if left >= 100.0 - f64::EPSILON {
            "timeline-ruler-tick end"
        } else {
            "timeline-ruler-tick"
        };
        ruler_ticks.push((
            tick,
            left,
            fmt_timeline_time(seconds, show_milliseconds),
            class,
        ));
    }
    // A non-integral duration creates a final exact-duration label shortly
    // after the last regular tick. At low zoom, keep the useful end label and
    // remove its neighbour when the two labels cannot fit without overlap.
    if ruler_ticks.len() >= 2 {
        let minimum_end_label_gap = 76.0 * 100.0 / content_pixels.max(1.0);
        let last_index = ruler_ticks.len() - 1;
        if ruler_ticks[last_index].1 - ruler_ticks[last_index - 1].1 < minimum_end_label_gap {
            ruler_ticks.remove(last_index - 1);
        }
    }
    let ruler_step_percent = ruler_interval * 100.0 / duration_seconds.max(f64::EPSILON);

    rsx! {
        section { class: "editor-timeline",
            id: "editor-timeline",
            style: "--playhead-position: {playhead_percent:.5}%;",
            div { class: "panel-heading timeline-heading",
                div { class: "timeline-toolbar-group timeline-toolbar-start",
                    button {
                        class: "timeline-tool-button",
                        title: "Undo",
                        aria_label: "Undo last edit",
                        disabled: busy() || !can_undo(),
                        onclick: move |_| submit_editor_history_action(
                            "undo_editor_edit", session, busy, error, can_undo, can_redo,
                            selected_clip_signal,
                        ),
                        Undo2 { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: "Redo",
                        aria_label: "Redo last undone edit",
                        disabled: busy() || !can_redo(),
                        onclick: move |_| submit_editor_history_action(
                            "redo_editor_edit", session, busy, error, can_undo, can_redo,
                            selected_clip_signal,
                        ),
                        Redo2 { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: if selected_clip.is_empty() {
                            "Select a clip to split"
                        } else if !can_split {
                            "Move the playhead inside the selected clip"
                        } else {
                            "Split selected clip at playhead"
                        },
                        aria_label: "Split selected clip at playhead",
                        disabled: busy() || !can_split,
                        onclick: move |_| {
                            let mut playing = playing;
                            playing.set(false);
                            if let Some(media) = editor_preview_media() {
                                let _ = media.pause();
                            }
                            seek_editor_media_to_timeline(snapped_playhead_seconds, false);
                            submit_editor_edit(
                                EditOperation::Split {
                                    clip_id: split_clip_id.clone(),
                                    timeline_ticks: snapped_playhead_ticks,
                                },
                                session, busy, error, can_undo, can_redo,
                            );
                        },
                        Scissors { size: 17, stroke_width: 2 }
                    }
                }
                div { class: "editor-preview-transport", aria_label: "Preview playback controls",
                    button {
                        class: "editor-transport-button",
                        title: "Back 10 seconds",
                        aria_label: "Back 10 seconds",
                        onclick: move |_| seek_editor_preview(
                            -10.0, duration_seconds, playhead_seconds, playing,
                        ),
                        Rewind { size: 18, stroke_width: 2 }
                    }
                    button {
                        class: "editor-transport-button editor-transport-play",
                        title: if playing() { "Pause" } else { "Play" },
                        aria_label: if playing() { "Pause preview" } else { "Play preview" },
                        onclick: move |_| toggle_editor_preview(playing, playhead_seconds),
                        if playing() {
                            Pause { class: "editor-pause-icon", size: 20, stroke_width: 2 }
                        } else {
                            Play { class: "editor-play-icon", size: 20, stroke_width: 2 }
                        }
                    }
                    button {
                        class: "editor-transport-button",
                        title: "Forward 10 seconds",
                        aria_label: "Forward 10 seconds",
                        onclick: move |_| seek_editor_preview(
                            10.0, duration_seconds, playhead_seconds, playing,
                        ),
                        FastForward { size: 18, stroke_width: 2 }
                    }
                }
                div { class: "timeline-toolbar-group timeline-toolbar-end",
                    span { class: "timeline-duration",
                        {format!(
                            "{} / {}",
                            fmt_timeline_time(current_seconds, show_milliseconds),
                            fmt_timeline_time(duration_seconds, show_milliseconds)
                        )}
                    }
                    div { class: "timeline-zoom-control", aria_label: "Timeline zoom",
                        button {
                            class: "timeline-tool-button",
                            title: "Zoom out timeline",
                            aria_label: "Zoom out timeline",
                            disabled: zoom_index() == 0,
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                zoom_index().saturating_sub(1),
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            Minus { size: 16, stroke_width: 2 }
                        }
                        button {
                            class: "timeline-zoom-value",
                            title: "Fit timeline to window",
                            aria_label: "Fit timeline to window",
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                0,
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            {format!("{zoom:.0}×")}
                        }
                        button {
                            class: "timeline-tool-button",
                            title: "Zoom in timeline",
                            aria_label: "Zoom in timeline",
                            disabled: zoom_index() + 1 >= TIMELINE_ZOOM_LEVELS.len(),
                            onclick: move |_| set_editor_timeline_zoom(
                                zoom_index,
                                (zoom_index() + 1).min(TIMELINE_ZOOM_LEVELS.len() - 1),
                                playhead_percent / 100.0,
                                timeline_scroll_left,
                                timeline_viewport_width,
                                timeline_scroll_width,
                            ),
                            Plus { size: 16, stroke_width: 2 }
                        }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: if selected_clip.is_empty() {
                            "Select a clip to delete"
                        } else {
                            "Delete selected clip"
                        },
                        aria_label: "Delete selected clip",
                        disabled: busy() || !can_delete_selected,
                        onclick: move |_| {
                            if delete_clip_id.is_empty() {
                                return;
                            }
                            submit_editor_edit(
                                EditOperation::DeleteClip {
                                    clip_id: delete_clip_id.clone(),
                                },
                                session, busy, error, can_undo, can_redo,
                            );
                            let mut selected_clip_signal = selected_clip_signal;
                            selected_clip_signal.set(String::new());
                        },
                        Trash { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: "Expand timeline — Work in progress",
                        aria_label: "Expand timeline — Work in progress",
                        onclick: {
                            let on_notice = on_notice.clone();
                            move |_| on_notice.call(String::from(
                                "Expand timeline is a work in progress and is not available yet."
                            ))
                        },
                        Maximize2 { size: 17, stroke_width: 2 }
                    }
                    button {
                        class: "timeline-tool-button",
                        title: "More timeline actions — Work in progress",
                        aria_label: "More timeline actions — Work in progress",
                        onclick: {
                            let on_notice = on_notice.clone();
                            move |_| on_notice.call(String::from(
                                "More timeline actions are a work in progress and are not available yet."
                            ))
                        },
                        Ellipsis { size: 18, stroke_width: 2 }
                    }
                }
            }
            div {
                id: "editor-timeline-scroll",
                class: "timeline-scroll",
                onscroll: move |_| sync_editor_timeline_scroll_metrics(
                    timeline_scroll_left,
                    timeline_viewport_width,
                    timeline_scroll_width,
                ),
                div {
                    class: "timeline-grid",
                    style: "width: {timeline_width_percent:.0}%;",
                    div { class: "timeline-ruler-label" }
                    div {
                        id: "editor-timeline-ruler",
                        class: if scrubbing() { "timeline-ruler scrubbing" } else { "timeline-ruler" },
                        style: "--timeline-ruler-step: {ruler_step_percent:.8}%;",
                        onpointerdown: move |event| {
                            event.prevent_default();
                            let Some(fraction) = editor_timeline_pointer_fraction(
                                event.data().element_coordinates().x,
                            ) else {
                                return;
                            };
                            let snapped_seconds = snap_timeline_seconds(
                                duration_seconds * fraction,
                                duration_seconds,
                                frame_rate_numerator,
                                frame_rate_denominator,
                            );
                            let fraction = snapped_seconds / duration_seconds.max(f64::EPSILON);
                            if let Some(media) = editor_preview_media() {
                                if let Some(ruler) = editor_timeline_ruler() {
                                    let _ = ruler.set_pointer_capture(event.data().pointer_id());
                                }
                                let should_resume = !media.paused();
                                resume_after_scrub.set(should_resume);
                                if should_resume {
                                    let mut playing = playing;
                                    playing.set(false);
                                    let _ = media.pause();
                                }
                                scrubbing.set(true);
                                seek_editor_preview_to_fraction(
                                    fraction, duration_seconds, playhead_seconds, false,
                                );
                            }
                        },
                        onpointermove: move |event| {
                            if scrubbing() {
                                event.prevent_default();
                                if let Some(fraction) = editor_timeline_pointer_fraction(
                                    event.data().element_coordinates().x,
                                ) {
                                    let snapped_seconds = snap_timeline_seconds(
                                        duration_seconds * fraction,
                                        duration_seconds,
                                        frame_rate_numerator,
                                        frame_rate_denominator,
                                    );
                                    let fraction = snapped_seconds
                                        / duration_seconds.max(f64::EPSILON);
                                    seek_editor_preview_to_fraction(
                                        fraction, duration_seconds, playhead_seconds, false,
                                    );
                                }
                            }
                        },
                        onpointerup: move |event| {
                            if scrubbing() {
                                if let Some(fraction) = editor_timeline_pointer_fraction(
                                    event.data().element_coordinates().x,
                                ) {
                                    let snapped_seconds = snap_timeline_seconds(
                                        duration_seconds * fraction,
                                        duration_seconds,
                                        frame_rate_numerator,
                                        frame_rate_denominator,
                                    );
                                    let fraction = snapped_seconds
                                        / duration_seconds.max(f64::EPSILON);
                                    seek_editor_preview_to_fraction(
                                        fraction, duration_seconds, playhead_seconds, false,
                                    );
                                }
                            }
                            finish_editor_scrub(
                                scrubbing,
                                resume_after_scrub,
                                Some(event.data().pointer_id()),
                            );
                        },
                        onpointercancel: move |event| finish_editor_scrub(
                            scrubbing,
                            resume_after_scrub,
                            Some(event.data().pointer_id()),
                        ),
                        onlostpointercapture: move |_| finish_editor_scrub(
                            scrubbing,
                            resume_after_scrub,
                            None,
                        ),
                        for (tick, left, label, tick_class) in ruler_ticks {
                            span {
                                class: "{tick_class}",
                                key: "tick-{tick}",
                                style: "left: {left:.8}%;",
                                "{label}"
                            }
                        }
                        span {
                            class: "timeline-playhead-marker",
                            aria_hidden: "true"
                        }
                    }
                    div { class: "timeline-ruler-add-spacer" }
                    for track in project.tracks.iter() {
                        div { class: "timeline-track-row", key: "{track.id}",
                            if matches!(track.kind, TrackKind::Microphone | TrackKind::SystemAudio) {
                                button {
                                    class: if track.muted {
                                        "timeline-track-label timeline-track-mute muted"
                                    } else {
                                        "timeline-track-label timeline-track-mute"
                                    },
                                    title: if track.muted {
                                        format!("Unmute {}", track.name)
                                    } else {
                                        format!("Mute {}", track.name)
                                    },
                                    aria_label: if track.muted {
                                        format!("Unmute {}", track.name)
                                    } else {
                                        format!("Mute {}", track.name)
                                    },
                                    aria_pressed: track.muted,
                                    disabled: busy(),
                                    onclick: {
                                        let track_id = track.id.clone();
                                        let muted = track.muted;
                                        move |_| submit_editor_edit(
                                            EditOperation::SetTrackMuted {
                                                track_id: track_id.clone(),
                                                muted: !muted,
                                            },
                                            session, busy, error, can_undo, can_redo,
                                        )
                                    },
                                    {timeline_track_icon(track.kind, track.muted)}
                                }
                            } else {
                                div {
                                    class: "timeline-track-label",
                                    title: "{track.name}",
                                    aria_label: "{track.name}",
                                    {timeline_track_icon(track.kind, false)}
                                }
                            }
                            div { class: "timeline-lane",
                                span {
                                    class: "timeline-playhead-segment",
                                    aria_hidden: "true"
                                }
                                for clip in track.clips.iter() {
                                    {
                                        let asset = project.assets.iter()
                                            .find(|asset| asset.id == clip.asset_id);
                                        let ripple_drag = asset.is_some_and(|asset| {
                                            matches!(asset.kind, AssetKind::Video | AssetKind::Image)
                                        });
                                        let has_cut_before = ripple_drag && track.clips.iter().any(|other| {
                                            other.id != clip.id
                                                && other.timeline_start_ticks.saturating_add(other.duration_ticks)
                                                    == clip.timeline_start_ticks
                                        });
                                        let has_cut_after = ripple_drag && track.clips.iter().any(|other| {
                                            other.id != clip.id
                                                && clip.timeline_start_ticks.saturating_add(clip.duration_ticks)
                                                    == other.timeline_start_ticks
                                        });
                                        let directly_dragged = drag_snapshot.as_ref()
                                            .is_some_and(|drag| drag.clip_id == clip.id);
                                        let displayed_start = drag_positions
                                            .get(&clip.id)
                                            .copied()
                                            .or_else(|| {
                                                drag_snapshot.as_ref()
                                                    .filter(|drag| drag.clip_id == clip.id)
                                                    .map(|drag| drag.proposed_start_ticks)
                                            })
                                            .unwrap_or(clip.timeline_start_ticks);
                                        let left = displayed_start as f64 * 100.0 / duration as f64;
                                        let width = clip.duration_ticks as f64 * 100.0 / duration as f64;
                                        let asset_name = asset
                                            .map(|asset| asset.relative_path.as_str())
                                            .unwrap_or("Missing asset");
                                        let waveform_path = asset
                                            .and_then(|asset| asset.waveform.as_ref())
                                            .map(|waveform| waveform_svg_path(waveform, clip, ticks_per_second))
                                            .unwrap_or_default();
                                        let thumbnail_source = asset_paths
                                            .iter()
                                            .find(|location| location.asset_id == clip.asset_id)
                                            .and_then(|location| location.thumbnail_path.as_deref())
                                            .map(convert_file_src);
                                        let has_thumbnail = thumbnail_source.is_some();
                                        let clip_id = clip.id.clone();
                                        let click_clip_id = clip.id.clone();
                                        let drag_clip_id = clip.id.clone();
                                        let clip_start_ticks = clip.timeline_start_ticks;
                                        let clip_duration_ticks = clip.duration_ticks;
                                        let element_id = timeline_clip_element_id(&clip.id);
                                        let pointer_element_id = element_id.clone();
                                        let selected = selected_clip == clip.id;
                                        let dragging = directly_dragged;
                                        let select_on_drag = on_select.clone();
                                        let select_on_click = on_select.clone();
                                        rsx! {
                                            button {
                                                id: "{element_id}",
                                                class: format!(
                                                    "timeline-clip timeline-clip-{}{}{}{}{}{}",
                                                    timeline_track_class(track.kind),
                                                    if selected { " selected" } else { "" },
                                                    if dragging { " dragging" } else { "" },
                                                    if track.muted || clip.audio.muted { " muted" } else { "" },
                                                    if has_cut_before { " cut-before" } else { "" },
                                                    if has_cut_after { " cut-after" } else { "" }
                                                ),
                                                key: "{clip.id}",
                                                style: format!("left: {left:.5}%; width: {width:.5}%;"),
                                                title: format!("{} · {asset_name}", track.name),
                                                aria_pressed: selected,
                                                draggable: false,
                                                onclick: move |_| select_on_click.call(click_clip_id.clone()),
                                                onpointerdown: move |event| {
                                                    if busy() {
                                                        return;
                                                    }
                                                    event.prevent_default();
                                                    select_on_drag.call(drag_clip_id.clone());
                                                    if let Some(element) = web_sys::window()
                                                        .and_then(|window| window.document())
                                                        .and_then(|document| document.get_element_by_id(&pointer_element_id))
                                                        .and_then(|element| element.dyn_into::<web_sys::HtmlElement>().ok())
                                                    {
                                                        let _ = element.set_pointer_capture(event.data().pointer_id());
                                                    }
                                                    dragging_clip.set(Some(TimelineClipDrag {
                                                        clip_id: drag_clip_id.clone(),
                                                        element_id: pointer_element_id.clone(),
                                                        pointer_id: event.data().pointer_id(),
                                                        pointer_start_x: event.data().client_coordinates().x,
                                                        original_start_ticks: clip_start_ticks,
                                                        proposed_start_ticks: clip_start_ticks,
                                                        duration_ticks: clip_duration_ticks,
                                                        ripple: ripple_drag,
                                                        committing: false,
                                                    }));
                                                },
                                                onpointermove: move |event| {
                                                    let Some(mut drag) = dragging_clip.read().as_ref()
                                                        .filter(|drag| drag.clip_id == clip_id && !drag.committing)
                                                        .cloned()
                                                    else {
                                                        return;
                                                    };
                                                    let Some(ruler_width) = editor_timeline_ruler()
                                                        .map(|ruler| f64::from(ruler.client_width()))
                                                        .filter(|width| *width > 0.0)
                                                    else {
                                                        return;
                                                    };
                                                    let delta_ticks = (event.data().client_coordinates().x
                                                        - drag.pointer_start_x)
                                                        / ruler_width
                                                        * duration as f64;
                                                    let raw_ticks = (drag.original_start_ticks as f64
                                                        + delta_ticks)
                                                        .clamp(
                                                            0.0,
                                                            duration.saturating_sub(drag.duration_ticks) as f64,
                                                        );
                                                    let snapped_seconds = snap_timeline_seconds(
                                                        raw_ticks / f64::from(ticks_per_second.max(1)),
                                                        duration_seconds,
                                                        frame_rate_numerator,
                                                        frame_rate_denominator,
                                                    );
                                                    drag.proposed_start_ticks = (snapped_seconds
                                                        * f64::from(ticks_per_second.max(1)))
                                                        .round()
                                                        .clamp(
                                                            0.0,
                                                            duration.saturating_sub(drag.duration_ticks) as f64,
                                                        ) as u64;
                                                    dragging_clip.set(Some(drag));
                                                },
                                                onpointerup: move |_| finish_timeline_clip_drag(
                                                    dragging_clip, true, session, busy, error,
                                                    can_undo, can_redo,
                                                ),
                                                onpointercancel: move |_| finish_timeline_clip_drag(
                                                    dragging_clip, false, session, busy, error,
                                                    can_undo, can_redo,
                                                ),
                                                onlostpointercapture: move |_| finish_timeline_clip_drag(
                                                    dragging_clip, true, session, busy, error,
                                                    can_undo, can_redo,
                                                ),
                                                if let Some(thumbnail_source) = thumbnail_source.as_ref() {
                                                    span { class: "timeline-clip-frames",
                                                        for frame_index in 0..6 {
                                                            img {
                                                                key: "{clip.id}-frame-{frame_index}",
                                                                src: thumbnail_source.clone(),
                                                                alt: ""
                                                            }
                                                        }
                                                    }
                                                } else if !waveform_path.is_empty() {
                                                    svg {
                                                        class: "timeline-waveform",
                                                        view_box: "0 0 1000 100",
                                                        preserve_aspect_ratio: "none",
                                                        path { d: "{waveform_path}" }
                                                    }
                                                }
                                                if !has_thumbnail && waveform_path.is_empty() {
                                                    span { class: "timeline-clip-name", "{asset_name}" }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            button {
                                class: "timeline-add-button",
                                title: format!("Add to {} — Work in progress", track.name),
                                aria_label: format!("Add to {} — Work in progress", track.name),
                                onclick: {
                                    let track_name = track.name.clone();
                                    let on_notice = on_notice.clone();
                                    move |_| on_notice.call(format!(
                                        "Adding media to {track_name} is a work in progress and is not available yet."
                                    ))
                                },
                                Plus { size: 17, stroke_width: 2 }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn ClipInspector(
    project: ProjectManifest,
    clip_id: String,
    on_close: EventHandler<()>,
    split_position: Signal<u32>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let selected = project.tracks.iter().find_map(|track| {
        track
            .clips
            .iter()
            .find(|clip| clip.id == clip_id)
            .map(|clip| (track, clip))
    });
    let Some((track, clip)) = selected else {
        return rsx! {};
    };
    let tick_step_u64 = (u64::from(project.timebase.ticks_per_second) / 2).max(1);
    let tick_step = tick_step_u64 as i64;
    let split_offset = if clip.duration_ticks > 1 {
        (clip.duration_ticks as u128 * u128::from(split_position()) / 1_000)
            .clamp(1, u128::from(clip.duration_ticks - 1)) as u64
    } else {
        0
    };
    let split_ticks = clip.timeline_start_ticks.saturating_add(split_offset);
    let asset = project
        .assets
        .iter()
        .find(|asset| asset.id == clip.asset_id);
    let asset_kind = asset.map(|asset| asset.kind);
    let asset_duration = asset.map(|asset| asset.duration_ticks).unwrap_or(0);
    let is_visual = matches!(asset_kind, Some(AssetKind::Video | AssetKind::Image));
    let is_audio = matches!(asset_kind, Some(AssetKind::Audio));
    let can_extend_start =
        clip.timeline_start_ticks >= tick_step_u64 && clip.source_start_ticks >= tick_step_u64;
    let can_trim = clip.duration_ticks > tick_step_u64;
    let source_end = clip.source_start_ticks.saturating_add(clip.duration_ticks);
    let timeline_end = clip
        .timeline_start_ticks
        .saturating_add(clip.duration_ticks);
    let can_extend_end = source_end <= asset_duration.saturating_sub(tick_step_u64)
        && timeline_end <= project.duration_ticks.saturating_sub(tick_step_u64);
    let can_move_earlier = clip.timeline_start_ticks >= tick_step_u64;
    let can_move_later = timeline_end <= project.duration_ticks.saturating_sub(tick_step_u64);
    let trim_start_extend_id = clip.id.clone();
    let trim_start_id = clip.id.clone();
    let trim_end_extend_id = clip.id.clone();
    let trim_end_id = clip.id.clone();
    let move_earlier_id = clip.id.clone();
    let move_later_id = clip.id.clone();
    let split_id = clip.id.clone();
    let horizontal_id = clip.id.clone();
    let vertical_id = clip.id.clone();
    let scale_id = clip.id.clone();
    let opacity_id = clip.id.clone();
    let audio_gain_id = clip.id.clone();
    let audio_mute_id = clip.id.clone();
    let track_id = track.id.clone();
    let visual = clip.visual;
    let audio = clip.audio;

    rsx! {
        aside { class: "clip-inspector",
            div { class: "clip-inspector-heading",
                div {
                    span { class: "eyebrow", "Selected clip" }
                    h3 { "{track.name}" }
                }
                div { class: "clip-inspector-heading-actions",
                    span { class: "inspector-time",
                        {fmt_timeline_ticks(clip.duration_ticks, project.timebase.ticks_per_second)}
                    }
                    button {
                        class: "clip-inspector-close",
                        title: "Close clip controls",
                        aria_label: "Close clip controls",
                        onclick: move |_| on_close.call(()),
                        X { size: 16, stroke_width: 2 }
                    }
                }
            }

            div { class: "inspector-section",
                h4 { "Timing" }
                div { class: "editor-button-grid",
                    button {
                        disabled: busy() || !can_extend_start,
                        onclick: move |_| submit_editor_edit(EditOperation::TrimStart {
                            clip_id: trim_start_extend_id.clone(), delta_ticks: -tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Extend start"
                    }
                    button {
                        disabled: busy() || !can_trim,
                        onclick: move |_| submit_editor_edit(EditOperation::TrimStart {
                            clip_id: trim_start_id.clone(), delta_ticks: tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Trim start"
                    }
                    button {
                        disabled: busy() || !can_extend_end,
                        onclick: move |_| submit_editor_edit(EditOperation::TrimEnd {
                            clip_id: trim_end_extend_id.clone(), delta_ticks: -tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Extend end"
                    }
                    button {
                        disabled: busy() || !can_trim,
                        onclick: move |_| submit_editor_edit(EditOperation::TrimEnd {
                            clip_id: trim_end_id.clone(), delta_ticks: tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Trim end"
                    }
                    button {
                        disabled: busy() || !can_move_earlier,
                        onclick: move |_| submit_editor_edit(EditOperation::Move {
                            clip_id: move_earlier_id.clone(), delta_ticks: -tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Move earlier"
                    }
                    button {
                        disabled: busy() || !can_move_later,
                        onclick: move |_| submit_editor_edit(EditOperation::Move {
                            clip_id: move_later_id.clone(), delta_ticks: tick_step,
                        }, session, busy, error, can_undo, can_redo),
                        "Move later"
                    }
                }
                label { class: "editor-control",
                    span { "Split position" output { {format!("{:.1}%", split_position() as f32 / 10.0)} } }
                    input {
                        r#type: "range", min: "1", max: "999", step: "1",
                        value: "{split_position}", disabled: busy(),
                        oninput: move |event| if let Ok(value) = event.value().parse::<u32>() {
                            let mut split_position = split_position;
                            split_position.set(value.clamp(1, 999));
                        }
                    }
                }
                div { class: "editor-button-grid",
                    button {
                        class: "editor-primary-action",
                        disabled: busy() || clip.duration_ticks <= 1,
                        onclick: move |_| submit_editor_edit(EditOperation::Split {
                            clip_id: split_id.clone(), timeline_ticks: split_ticks,
                        }, session, busy, error, can_undo, can_redo),
                        "Split clip"
                    }
                    button {
                        disabled: busy() || track.clips.len() < 2,
                        onclick: move |_| submit_editor_edit(EditOperation::StitchTrack {
                            track_id: track_id.clone(),
                        }, session, busy, error, can_undo, can_redo),
                        "Close track gaps"
                    }
                }
            }

            if is_visual {
                div { class: "inspector-section",
                    h4 { "Crop" }
                    for (label, value, maximum, edge) in [
                        ("Left", visual.crop_left, 9_900u16.saturating_sub(visual.crop_right), "left"),
                        ("Top", visual.crop_top, 9_900u16.saturating_sub(visual.crop_bottom), "top"),
                        ("Right", visual.crop_right, 9_900u16.saturating_sub(visual.crop_left), "right"),
                        ("Bottom", visual.crop_bottom, 9_900u16.saturating_sub(visual.crop_top), "bottom"),
                    ] {
                        {
                            let crop_id = clip.id.clone();
                            rsx! {
                                label { class: "editor-control", key: "{edge}",
                                    span { "{label}" output { {format!("{}%", value / 100)} } }
                                    input {
                                        r#type: "range", min: "0", max: "{maximum}", step: "100",
                                        value: "{value}", disabled: busy(),
                                        onchange: move |event| if let Ok(next) = event.value().parse::<u16>() {
                                            let (left, top, right, bottom) = match edge {
                                                "left" => (next, visual.crop_top, visual.crop_right, visual.crop_bottom),
                                                "top" => (visual.crop_left, next, visual.crop_right, visual.crop_bottom),
                                                "right" => (visual.crop_left, visual.crop_top, next, visual.crop_bottom),
                                                _ => (visual.crop_left, visual.crop_top, visual.crop_right, next),
                                            };
                                            submit_editor_edit(EditOperation::SetCrop {
                                                clip_id: crop_id.clone(), left, top, right, bottom,
                                            }, session, busy, error, can_undo, can_redo);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "inspector-section",
                    h4 { "Composition" }
                    label { class: "editor-control",
                        span { "Horizontal" output { {format!("{}%", visual.position_x_milli / 10)} } }
                        input {
                            r#type: "range", min: "-100000", max: "100000", step: "1000",
                            value: "{visual.position_x_milli}", disabled: busy(),
                            onchange: move |event| if let Ok(value) = event.value().parse::<i32>() {
                                submit_editor_edit(EditOperation::SetVisual {
                                    clip_id: horizontal_id.clone(), position_x_milli: value,
                                    position_y_milli: visual.position_y_milli,
                                    scale_milli: visual.scale_milli,
                                    opacity_milli: visual.opacity_milli,
                                }, session, busy, error, can_undo, can_redo);
                            }
                        }
                    }
                    label { class: "editor-control",
                        span { "Vertical" output { {format!("{}%", visual.position_y_milli / 10)} } }
                        input {
                            r#type: "range", min: "-100000", max: "100000", step: "1000",
                            value: "{visual.position_y_milli}", disabled: busy(),
                            onchange: move |event| if let Ok(value) = event.value().parse::<i32>() {
                                submit_editor_edit(EditOperation::SetVisual {
                                    clip_id: vertical_id.clone(), position_x_milli: visual.position_x_milli,
                                    position_y_milli: value, scale_milli: visual.scale_milli,
                                    opacity_milli: visual.opacity_milli,
                                }, session, busy, error, can_undo, can_redo);
                            }
                        }
                    }
                    label { class: "editor-control",
                        span { "Scale" output { {format!("{}%", visual.scale_milli / 10)} } }
                        input {
                            r#type: "range", min: "100", max: "4000", step: "10",
                            value: "{visual.scale_milli}", disabled: busy(),
                            onchange: move |event| if let Ok(value) = event.value().parse::<u16>() {
                                submit_editor_edit(EditOperation::SetVisual {
                                    clip_id: scale_id.clone(), position_x_milli: visual.position_x_milli,
                                    position_y_milli: visual.position_y_milli, scale_milli: value,
                                    opacity_milli: visual.opacity_milli,
                                }, session, busy, error, can_undo, can_redo);
                            }
                        }
                    }
                    label { class: "editor-control",
                        span { "Opacity" output { {format!("{}%", visual.opacity_milli / 10)} } }
                        input {
                            r#type: "range", min: "0", max: "1000", step: "10",
                            value: "{visual.opacity_milli}", disabled: busy(),
                            onchange: move |event| if let Ok(value) = event.value().parse::<u16>() {
                                submit_editor_edit(EditOperation::SetVisual {
                                    clip_id: opacity_id.clone(), position_x_milli: visual.position_x_milli,
                                    position_y_milli: visual.position_y_milli,
                                    scale_milli: visual.scale_milli, opacity_milli: value,
                                }, session, busy, error, can_undo, can_redo);
                            }
                        }
                    }
                }
            }

            if is_audio {
                div { class: "inspector-section",
                    h4 { "Audio" }
                    label { class: "editor-control",
                        span { "Volume" output { {format!("{}%", audio.gain_milli / 10)} } }
                        input {
                            r#type: "range", min: "0", max: "4000", step: "10",
                            value: "{audio.gain_milli}", disabled: busy() || audio.muted,
                            onchange: move |event| if let Ok(value) = event.value().parse::<u16>() {
                                submit_editor_edit(EditOperation::SetAudio {
                                    clip_id: audio_gain_id.clone(), gain_milli: value, muted: audio.muted,
                                }, session, busy, error, can_undo, can_redo);
                            }
                        }
                    }
                    button {
                        class: if audio.muted { "editor-toggle active" } else { "editor-toggle" },
                        disabled: busy(),
                        aria_pressed: audio.muted,
                        onclick: move |_| submit_editor_edit(EditOperation::SetAudio {
                            clip_id: audio_mute_id.clone(), gain_milli: audio.gain_milli,
                            muted: !audio.muted,
                        }, session, busy, error, can_undo, can_redo),
                        {if audio.muted { "Unmute clip" } else { "Mute clip" }}
                    }
                }
            }
        }
    }
}

#[component]
fn AlertModal(message: String, on_close: EventHandler<()>) -> Element {
    let close_from_backdrop = on_close.clone();
    rsx! {
        div { class: "app-alert-modal-layer",
            button {
                class: "app-alert-modal-backdrop",
                aria_label: "Close message",
                onclick: move |_| close_from_backdrop.call(())
            }
            section {
                class: "app-alert-modal",
                role: "alertdialog",
                aria_modal: "true",
                aria_labelledby: "app-alert-title",
                aria_describedby: "app-alert-description",
                h2 { id: "app-alert-title", "Coming soon" }
                p { id: "app-alert-description", "{message}" }
                div { class: "app-alert-modal-actions",
                    button {
                        autofocus: true,
                        onclick: move |_| on_close.call(()),
                        "Got it"
                    }
                }
            }
        }
    }
}

#[component]
fn EditorWindow(on_recorder: EventHandler<()>, show_projects_initially: bool) -> Element {
    let mut session = use_signal(|| None::<EditorSessionInfo>);
    let mut error = use_signal(String::new);
    let mut selected_clip = use_signal(String::new);
    let mut split_position = use_signal(|| 500u32);
    let mut recordings = use_signal(Vec::<EditorRecordingEntry>::new);
    let mut projects_loading = use_signal(|| true);
    let mut show_library = use_signal(|| show_projects_initially);
    let mut project_menu_open = use_signal(|| false);
    let edit_busy = use_signal(|| false);
    let preview_playing = use_signal(|| false);
    let preview_time = use_signal(|| 0.0f64);
    let mut project_name = use_signal(String::new);
    let rename_busy = use_signal(|| false);
    let mut can_undo = use_signal(|| false);
    let mut can_redo = use_signal(|| false);
    let mut deleting_recording = use_signal(String::new);
    let mut pending_recording_deletion = use_signal(|| None::<PendingRecordingDeletion>);
    let mut editor_notice = use_signal(|| None::<String>);

    use_future(move || async move {
        match serde_wasm_bindgen::from_value::<EditorRecordingListResp>(
            invoke("list_editor_recordings", JsValue::UNDEFINED).await,
        ) {
            Ok(EditorRecordingListResp {
                ok: true,
                data: Some(entries),
                ..
            }) => {
                recordings.set(entries);
                error.set(String::new());
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not list Kelios recordings.")),
            ),
            Err(_) => error.set(String::from("Unexpected recording list response.")),
        }
        projects_loading.set(false);
    });

    use_future(move || async move {
        loop {
            let raw = invoke("get_editor_session", JsValue::UNDEFINED).await;
            match serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(raw) {
                Ok(Some(next)) => {
                    let changed = session
                        .read()
                        .as_ref()
                        .map(|current| {
                            current.output_path != next.output_path
                                || current.project != next.project
                        })
                        .unwrap_or(true);
                    if changed {
                        project_name.set(next.project.project_id.clone());
                        let selected_exists = next.project.tracks.iter().any(|track| {
                            track
                                .clips
                                .iter()
                                .any(|clip| clip.id == *selected_clip.read())
                        });
                        if !selected_exists {
                            selected_clip.set(String::new());
                        }
                        session.set(Some(next));
                        refresh_editor_history_state(can_undo, can_redo).await;
                        error.set(String::new());
                    }
                }
                Ok(None) => {}
                Err(_) => error.set(String::from("Could not load the editor project.")),
            }
            sleep_ms(500).await;
        }
    });
    let back_from_rail = on_recorder.clone();
    let back_from_empty = on_recorder;
    let active_output_path = session
        .read()
        .as_ref()
        .map(|active| active.output_path.clone())
        .unwrap_or_default();
    let has_other_projects = recordings
        .read()
        .iter()
        .any(|recording| recording.path != active_output_path);

    rsx! {
        link { rel: "stylesheet", href: CSS }
        main { class: "editor-window",
            aside { class: "editor-rail",
                div { class: "editor-brand", "K" }
                nav { class: "editor-rail-nav", aria_label: "Kelios workspace",
                    button {
                        class: "editor-rail-tab",
                        onclick: move |_| back_from_rail.call(()),
                        span { class: "editor-rail-icon", Video { size: 22, stroke_width: 2 } }
                        small { "Record" }
                    }
                    button { class: "editor-rail-tab active", aria_current: "page",
                        span { class: "editor-rail-icon", Clapperboard { size: 22, stroke_width: 2 } }
                        small { "Editor" }
                    }
                }
                div { class: "editor-rail-spacer" }
                nav { class: "editor-rail-nav editor-rail-nav-bottom", aria_label: "Settings and help",
                    div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                        span { class: "editor-rail-icon", Settings { size: 21, stroke_width: 2 } }
                        small { "Settings" }
                    }
                    div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                        span { class: "editor-rail-icon", CircleQuestionMark { size: 21, stroke_width: 2 } }
                        small { "Help" }
                    }
                }
            }
            div { class: "editor-main",
                if !show_library() {
                    if session.read().is_some() {
                        header { class: "editor-window-header",
                            div { class: "editor-project-navigation",
                                button {
                                    class: "editor-project-back",
                                    aria_label: "Back to projects",
                                    title: "Back to projects",
                                    onclick: move |_| {
                                        project_menu_open.set(false);
                                        show_library.set(true);
                                    },
                                    ArrowLeft { size: 18, stroke_width: 2 }
                                }
                                form {
                                    class: "editor-project-name-form",
                                    onsubmit: move |event| {
                                        event.prevent_default();
                                        submit_editor_rename(
                                            project_name(), project_name, session, recordings,
                                            rename_busy, error, can_undo, can_redo,
                                        );
                                    },
                                    input {
                                        class: "editor-project-name-input",
                                        aria_label: "Project file or folder name",
                                        title: "Edit project file or folder name",
                                        value: "{project_name}",
                                        maxlength: "128",
                                        disabled: rename_busy(),
                                        oninput: move |event| project_name.set(event.value()),
                                        onblur: move |_| submit_editor_rename(
                                            project_name(), project_name, session, recordings,
                                            rename_busy, error, can_undo, can_redo,
                                        )
                                    }
                                    if !rename_busy() {
                                        Pencil {
                                            class: "editor-project-edit-icon",
                                            size: 14,
                                            stroke_width: 2
                                        }
                                    }
                                }
                                button {
                                    class: "editor-project-switcher",
                                    aria_label: "Choose another project",
                                    title: "Choose another project",
                                    aria_expanded: project_menu_open(),
                                    onclick: move |_| project_menu_open.toggle(),
                                    ChevronDown { size: 16, stroke_width: 2 }
                                }
                                if project_menu_open() {
                                    div {
                                        class: "editor-project-menu-dismiss",
                                        onclick: move |_| project_menu_open.set(false)
                                    }
                                    div { class: "editor-project-menu",
                                        if has_other_projects {
                                            for recording in recordings.read().iter() {
                                                if recording.path != active_output_path {
                                                    button {
                                                        class: "editor-project-menu-item",
                                                        key: "switch-{recording.path}",
                                                        disabled: projects_loading(),
                                                        onclick: {
                                                            let path = recording.path.clone();
                                                            move |_| {
                                                                let path = path.clone();
                                                                async move {
                                                                    projects_loading.set(true);
                                                                    match load_editor_recording(path).await {
                                                                        Ok(next) => {
                                                                            project_name.set(next.project.project_id.clone());
                                                                            session.set(Some(next));
                                                                            selected_clip.set(String::new());
                                                                            can_undo.set(false);
                                                                            can_redo.set(false);
                                                                            project_menu_open.set(false);
                                                                            error.set(String::new());
                                                                        }
                                                                        Err(message) => error.set(message),
                                                                    }
                                                                    projects_loading.set(false);
                                                                }
                                                            }
                                                        },
                                                        b { "{recording.name}" }
                                                        small {
                                                            {format!(
                                                                "{} track{}{}",
                                                                recording.track_count,
                                                                if recording.track_count == 1 { "" } else { "s" },
                                                                recording.duration_s
                                                                    .map(|duration| format!(" · {}", fmt_media_duration(duration)))
                                                                    .unwrap_or_default()
                                                            )}
                                                        }
                                                    }
                                                }
                                            }
                                        } else {
                                            div { class: "editor-project-menu-empty", "No other projects" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if show_library() || session.read().is_none() {
                    section { class: "editor-library",
                        if projects_loading() {
                            div { class: "editor-library-empty", "Loading projects…" }
                        } else if recordings.read().is_empty() {
                            div { class: "editor-library-empty",
                                h2 { "No recordings yet" }
                                p { "Record something in Kelios and it will appear here automatically." }
                                button {
                                    class: "editor-empty-action",
                                    onclick: move |_| back_from_empty.call(()),
                                    "Go to Recorder"
                                }
                            }
                        } else {
                            div { class: "editor-library-list",
                                for recording in recordings.read().iter() {
                                    article {
                                        class: "editor-library-project",
                                        key: "{recording.path}",
                                        button {
                                            class: "editor-library-project-open",
                                            disabled: projects_loading() || !deleting_recording.read().is_empty(),
                                            aria_label: format!("Open {}", recording.name),
                                            onclick: {
                                                let path = recording.path.clone();
                                                move |_| {
                                                    let path = path.clone();
                                                    async move {
                                                        projects_loading.set(true);
                                                        match load_editor_recording(path).await {
                                                            Ok(next) => {
                                                                project_name.set(next.project.project_id.clone());
                                                                session.set(Some(next));
                                                                selected_clip.set(String::new());
                                                                can_undo.set(false);
                                                                can_redo.set(false);
                                                                show_library.set(false);
                                                                error.set(String::new());
                                                            }
                                                            Err(message) => error.set(message),
                                                        }
                                                        projects_loading.set(false);
                                                    }
                                                }
                                            },
                                            span { class: "editor-project-thumbnail",
                                                if let Some(thumbnail_path) = recording.thumbnail_path.as_ref() {
                                                    img {
                                                        src: convert_file_src(thumbnail_path),
                                                        alt: "",
                                                        loading: "lazy"
                                                    }
                                                } else {
                                                    Clapperboard { size: 24, stroke_width: 1 }
                                                }
                                            }
                                            span { class: "editor-project-copy",
                                                b { "{recording.name}" }
                                                small {
                                                    {format!(
                                                        "{} · {} track{}{}",
                                                        fmt_file_size(recording.size_bytes),
                                                        recording.track_count,
                                                        if recording.track_count == 1 { "" } else { "s" },
                                                        recording.duration_s
                                                            .map(|duration| format!(" · {}", fmt_media_duration(duration)))
                                                            .unwrap_or_default()
                                                    )}
                                                }
                                            }
                                        }
                                        button {
                                            class: "editor-project-delete",
                                            title: format!("Delete {}", recording.name),
                                            aria_label: format!("Delete {}", recording.name),
                                            disabled: projects_loading() || !deleting_recording.read().is_empty(),
                                            onclick: {
                                                let path = recording.path.clone();
                                                let name = recording.name.clone();
                                                move |_| {
                                                    error.set(String::new());
                                                    pending_recording_deletion.set(Some(
                                                        PendingRecordingDeletion {
                                                            path: path.clone(),
                                                            name: name.clone(),
                                                        },
                                                    ));
                                                }
                                            },
                                            Trash { size: 17, stroke_width: 2 }
                                        }
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(active) = session.read().as_ref() {
                    div { class: "editor-workspace",
                        div {
                            class: if selected_clip.read().is_empty() {
                                "editor-upper-workspace"
                            } else {
                                "editor-upper-workspace inspector-open"
                            },
                            EditorPreview {
                                project: active.project.clone(),
                                selected_clip: selected_clip(),
                                asset_paths: active.asset_paths.clone(),
                                playing: preview_playing,
                                playhead_seconds: preview_time,
                            }
                            if !selected_clip.read().is_empty() {
                                ClipInspector {
                                    project: active.project.clone(),
                                    clip_id: selected_clip(),
                                    on_close: move |_| {
                                        selected_clip.set(String::new());
                                        split_position.set(500);
                                    },
                                    split_position,
                                    session,
                                    busy: edit_busy,
                                    error,
                                    can_undo,
                                    can_redo,
                                }
                            }
                        }
                        TimelineView {
                            project: active.project.clone(),
                            asset_paths: active.asset_paths.clone(),
                            selected_clip: selected_clip(),
                            playing: preview_playing,
                            playhead_seconds: preview_time,
                            session,
                            busy: edit_busy,
                            error,
                            can_undo,
                            can_redo,
                            selected_clip_signal: selected_clip,
                            on_notice: move |message| editor_notice.set(Some(message)),
                            on_select: move |clip_id| {
                                selected_clip.set(clip_id);
                                split_position.set(500);
                            }
                        }
                    }
                }
                if let Some(candidate) = pending_recording_deletion() {
                    div { class: "editor-delete-modal-layer",
                        button {
                            class: "editor-delete-modal-backdrop",
                            aria_label: "Cancel deletion",
                            onclick: move |_| {
                                if deleting_recording.read().is_empty() {
                                    pending_recording_deletion.set(None);
                                    error.set(String::new());
                                }
                            }
                        }
                        section {
                            class: "editor-delete-modal",
                            role: "alertdialog",
                            aria_modal: "true",
                            aria_labelledby: "editor-delete-title",
                            aria_describedby: "editor-delete-description",
                            h2 { id: "editor-delete-title", "Delete recording?" }
                            p {
                                id: "editor-delete-description",
                                "“{candidate.name}” and its project files will be permanently deleted. This cannot be undone."
                            }
                            if !error.read().is_empty() {
                                p { class: "editor-delete-modal-error", "{error}" }
                            }
                            div { class: "editor-delete-modal-actions",
                                button {
                                    class: "secondary",
                                    autofocus: true,
                                    disabled: !deleting_recording.read().is_empty(),
                                    onclick: move |_| {
                                        pending_recording_deletion.set(None);
                                        error.set(String::new());
                                    },
                                    "Cancel"
                                }
                                button {
                                    class: "danger",
                                    disabled: !deleting_recording.read().is_empty(),
                                    onclick: {
                                        let path = candidate.path.clone();
                                        move |_| {
                                            let path = path.clone();
                                            async move {
                                                deleting_recording.set(path.clone());
                                                match delete_editor_recording_path(path.clone()).await {
                                                    Ok(()) => {
                                                        recordings.write().retain(|entry| entry.path != path);
                                                        if session.read().as_ref().is_some_and(
                                                            |active| active.output_path == path
                                                        ) {
                                                            session.set(None);
                                                            selected_clip.set(String::new());
                                                            project_name.set(String::new());
                                                            can_undo.set(false);
                                                            can_redo.set(false);
                                                        }
                                                        pending_recording_deletion.set(None);
                                                        error.set(String::new());
                                                    }
                                                    Err(message) => error.set(message),
                                                }
                                                deleting_recording.set(String::new());
                                            }
                                        }
                                    },
                                    if deleting_recording.read().is_empty() {
                                        "Delete"
                                    } else {
                                        "Deleting…"
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(message) = editor_notice() {
                    AlertModal {
                        message,
                        on_close: move |_| editor_notice.set(None)
                    }
                }
                if pending_recording_deletion.read().is_none() && !error.read().is_empty() {
                    p { class: "error editor-error", "{error}" }
                }
            }
        }
    }
}

/// The cam-bubble window loads the same bundle with a `#bubble` hash and
/// renders only the floating camera tile (no settings, no hooks shared).
fn window_hash_is(hash: &str) -> bool {
    web_sys::window()
        .and_then(|window| window.location().hash().ok())
        .as_deref()
        == Some(hash)
}

fn set_transparent_document_background() {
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
        let _ = invoke("stop_recording", JsValue::UNDEFINED).await;
        control_busy.set(false);
    };

    let current = status.read().clone();
    rsx! {
        link { rel: "stylesheet", href: CSS }
        div { class: "floating-recording-shell",
            div {
                class: "floating-recording-pill",
                "data-tauri-drag-region": true,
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

fn RecordingPreview() -> Element {
    let mut live = use_signal(|| false);

    use_future(move || async move {
        set_transparent_document_background();
        let mut last_sequence = None;
        loop {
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
        link { rel: "stylesheet", href: CSS }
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

fn Bubble() -> Element {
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
        set_transparent_document_background();
        return rsx! { Bubble {} };
    }
    if window_hash_is("#countdown") {
        set_transparent_document_background();
        return rsx! { CountdownOverlay {} };
    }
    if window_hash_is("#controls") {
        set_transparent_document_background();
        return rsx! { RecordingControls {} };
    }
    if window_hash_is("#recording-preview") {
        set_transparent_document_background();
        return rsx! { RecordingPreview {} };
    }
    let mut workspace = use_signal(|| String::from("recorder"));
    let mut status = use_signal(StatusInfo::default);
    let mut platform = use_signal(String::new);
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
    let mut separate_media = use_signal(|| true);
    let mut mic_devices = use_signal(Vec::<AudioDevice>::new);
    let mut sys_devices = use_signal(Vec::<AudioDevice>::new);
    // Empty string = Windows default endpoint.
    let mut mic_device = use_signal(String::new);
    let mut system_device = use_signal(String::new);
    let mut mic_gain = use_signal(|| 100u32);
    let mut system_gain = use_signal(|| 100u32);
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
    let mut system_level = use_signal(|| 0.0f32);
    let mut system_meter_state = use_signal(String::new);
    let mut system_meter_failed = use_signal(|| false);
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
                let recording_path = info.output_path.clone();
                saved_path.set(recording_path);
                done.set(Some(info));
            }
            sleep_ms(500).await;
        }
    });

    // Refresh volatile display/window handles and titles while the app runs.
    use_future(move || async move {
        loop {
            let raw = invoke("list_capture_targets", JsValue::UNDEFINED).await;
            if let Ok(targets) = serde_wasm_bindgen::from_value::<Vec<CaptureTargetInfo>>(raw) {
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
        let raw = invoke("get_platform", JsValue::UNDEFINED).await;
        if let Ok(value) = serde_wasm_bindgen::from_value::<String>(raw) {
            platform.set(value);
        }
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
        let targets = capture_targets.read().iter().cloned().collect::<Vec<_>>();
        spawn(async move {
            // Let Dioxus mount the canvases before native previews arrive.
            sleep_ms(60).await;
            for target in targets {
                if !source_picker_open() {
                    return;
                }
                let canvas_id = capture_preview_canvas_id(&target.id);
                let args =
                    serde_wasm_bindgen::to_value(&CapturePreviewArgs { id: target.id }).unwrap();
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
            let meter_gain = *mic_gain.read() as f32 / 100.0;
            let meter_want = format!("{}@{}@{}", meter_enabled, meter_device, *mic_gain.read());
            if meter_state.read().as_str() != meter_want {
                let args = serde_wasm_bindgen::to_value(&MeterArgs {
                    enabled: meter_enabled,
                    device: if meter_device.is_empty() {
                        None
                    } else {
                        Some(meter_device)
                    },
                    gain: meter_gain,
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

            let system_meter_enabled = *system.read();
            let system_meter_device = system_device.read().clone();
            let system_meter_gain = *system_gain.read() as f32 / 100.0;
            let system_meter_want = format!(
                "{}@{}@{}",
                system_meter_enabled,
                system_meter_device,
                *system_gain.read()
            );
            if system_meter_state.read().as_str() != system_meter_want {
                let args = serde_wasm_bindgen::to_value(&MeterArgs {
                    enabled: system_meter_enabled,
                    device: if system_meter_device.is_empty() {
                        None
                    } else {
                        Some(system_meter_device)
                    },
                    gain: system_meter_gain,
                })
                .unwrap();
                match serde_wasm_bindgen::from_value::<Ack>(
                    invoke("configure_system_meter", args).await,
                ) {
                    Ok(ack) if ack.ok => {
                        if *system_meter_failed.read() {
                            error.set(String::new());
                            system_meter_failed.set(false);
                        }
                    }
                    Ok(ack) => {
                        error.set(
                            ack.error
                                .unwrap_or_else(|| String::from("system audio meter failed")),
                        );
                        system_meter_failed.set(true);
                    }
                    Err(_) => {
                        error.set(String::from("unexpected response from system audio meter"));
                        system_meter_failed.set(true);
                    }
                }
                system_meter_state.set(system_meter_want);
            }

            if system_meter_enabled {
                let raw = invoke("get_system_level", JsValue::UNDEFINED).await;
                if let Ok(level) = serde_wasm_bindgen::from_value::<f32>(raw) {
                    system_level.set(level.clamp(0.0, 1.0));
                }
            } else {
                system_level.set(0.0);
            }

            let cam = camera_sel.read().clone();
            let place = corner.read().clone();
            // Stable key so device/corner changes are detected, including
            // "__default__" vs explicit IDs. Size is owned by the bubble.
            let want = if workspace.read().starts_with("editor") || cam.is_empty() {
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
            mic_gain,
            system_gain,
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
                let overlay_args =
                    serde_wasm_bindgen::to_value(&CountdownOverlayArgs { value }).unwrap();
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
                mic_gain: *mic_gain.read() as f32 / 100.0,
                system_gain: *system_gain.read() as f32 / 100.0,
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
            match serde_wasm_bindgen::from_value::<Ack>(invoke(command, JsValue::UNDEFINED).await) {
                Ok(ack) if ack.ok => {}
                Ok(ack) => error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("recording control failed")),
                ),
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

    let edit_recording = move |_| {
        to_owned![done, error, workspace];
        async move {
            match serde_wasm_bindgen::from_value::<Ack>(
                invoke(
                    "set_main_workspace",
                    serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: true }).unwrap(),
                )
                .await,
            ) {
                Ok(response) if response.ok => {
                    done.set(None);
                    error.set(String::new());
                    workspace.set(String::from("editor-direct"));
                }
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("could not open editor")),
                ),
                Err(_) => error.set(String::from("unexpected editor response")),
            }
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
        if workspace.read().starts_with("editor") {
            EditorWindow {
                show_projects_initially: workspace.read().as_str() == "editor",
                on_recorder: move |_| async move {
                    let args = serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: false }).unwrap();
                    let raw = invoke("set_main_workspace", args).await;
                    if serde_wasm_bindgen::from_value::<Ack>(raw).map(|response| response.ok).unwrap_or(false) {
                        workspace.set(String::from("recorder"));
                    }
                }
            }
        } else {
          main {
            class: "container recorder-workspace",
            aside { class: "editor-rail recorder-rail",
                div { class: "editor-brand", "K" }
                nav { class: "editor-rail-nav", aria_label: "Kelios workspace",
                    button { class: "editor-rail-tab active", aria_current: "page",
                        span { class: "editor-rail-icon", Video { size: 22, stroke_width: 2 } }
                        small { "Record" }
                    }
                    button {
                        class: "editor-rail-tab",
                        disabled: recording,
                        onclick: move |_| async move {
                            let args = serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: true }).unwrap();
                            let raw = invoke("set_main_workspace", args).await;
                            match serde_wasm_bindgen::from_value::<Ack>(raw) {
                                Ok(response) if response.ok => workspace.set(String::from("editor")),
                                Ok(response) => error.set(response.error.unwrap_or_else(|| String::from("could not open editor"))),
                                Err(_) => error.set(String::from("unexpected editor response")),
                            }
                        },
                        span { class: "editor-rail-icon", Clapperboard { size: 22, stroke_width: 2 } }
                        small { "Editor" }
                    }
                }
                div { class: "editor-rail-spacer" }
                nav { class: "editor-rail-nav editor-rail-nav-bottom", aria_label: "Settings and help",
                    div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                        span { class: "editor-rail-icon", Settings { size: 21, stroke_width: 2 } }
                        small { "Settings" }
                    }
                    div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                        span { class: "editor-rail-icon", CircleQuestionMark { size: 21, stroke_width: 2 } }
                        small { "Help" }
                    }
                }
            }
            if recording {
                header {
                    class: "header recorder-status-bar",
                    span {
                        class: "badge live",
                        {if paused {
                            String::from("PAUSED")
                        } else {
                            format!("REC · {recording_fps} FPS")
                        }}
                    }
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
                if platform.read().as_str() == "macos" {
                    "During recording: "
                    b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "⇧F8" } " → 4×. "
                    "Hold fn if your Mac uses the function keys for system controls. Press the active shortcut again to reset zoom. Auto uses your display refresh rate."
                } else {
                    "During recording: "
                    b { "F6" } " → 1.5×, " b { "F7" } " → 2.5×, " b { "Shift+F8" } " → 4×. "
                    "Press the active shortcut again to reset zoom. Auto uses your display refresh rate."
                }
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
                        "Recommended for editing. Off saves one combined video; On preserves screen, camera, microphone, and system audio as separate synchronized tracks."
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
                            class: if displayed_audio_level(*mic_level.read()) * 12.0 > i as f32 {
                                if i >= 9 { "seg-on hot" } else { "seg-on" }
                            } else {
                                ""
                            }
                        }
                    }
                }
            }

            div {
                class: "format-row",
                div { class: "setting-copy",
                    span { class: "format-label", "Microphone volume" }
                    span { class: "setting-note", "Recorded input gain" }
                }
                div { class: "volume-control",
                    input {
                        class: "volume-slider",
                        r#type: "range",
                        min: "0",
                        max: "200",
                        step: "1",
                        value: "{mic_gain}",
                        disabled: busy() || recording || !*mic.read(),
                        aria_label: "Microphone recording volume",
                        oninput: move |event| {
                            if let Ok(value) = event.value().parse::<u32>() {
                                mic_gain.set(value.min(200));
                            }
                        }
                    }
                    output { class: "volume-value", "{mic_gain}%" }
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

            div {
                class: "format-row",
                span { class: "format-label", "System audio level" }
                div {
                    class: if *system.read() { "meter" } else { "meter disabled" },
                    aria_label: "Live system audio level",
                    for i in 0..12u32 {
                        span {
                            class: if displayed_audio_level(*system_level.read()) * 12.0 > i as f32 {
                                if i >= 9 { "seg-on hot" } else { "seg-on" }
                            } else {
                                ""
                            }
                        }
                    }
                }
            }

            div {
                class: "format-row",
                div { class: "setting-copy",
                    span { class: "format-label", "System audio volume" }
                    span { class: "setting-note", "Recorded input gain" }
                }
                div { class: "volume-control",
                    input {
                        class: "volume-slider",
                        r#type: "range",
                        min: "0",
                        max: "200",
                        step: "1",
                        value: "{system_gain}",
                        disabled: busy() || recording || !*system.read(),
                        aria_label: "System audio recording volume",
                        oninput: move |event| {
                            if let Ok(value) = event.value().parse::<u32>() {
                                system_gain.set(value.min(200));
                            }
                        }
                    }
                    output { class: "volume-value", "{system_gain}%" }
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
                    div {
                        class: "toast-file",
                        title: "{info.output_path}",
                        span {
                            class: "toast-file-name",
                            {info.output_path.rsplit(['/', '\\']).next().unwrap_or(&info.output_path)}
                        }
                    }
                    div { class: "toast-meta",
                        "{info.duration_s:.1}s · {info.fps} FPS · {info.format.to_uppercase()}"
                        {if info.separate_media { format!(" · {} tracks", info.track_count) } else { String::new() }}
                        {if info.audio && !info.separate_media { " · Audio" } else { "" }}
                    }
                    div { class: "toast-actions",
                        button {
                            class: "toast-btn toast-btn-primary",
                            onclick: edit_recording,
                            "Edit"
                        }
                        button {
                            class: "toast-btn",
                            onclick: open_file,
                            "Open"
                        }
                        button {
                            class: "toast-btn",
                            onclick: reveal_file,
                            "Location"
                        }
                    }
                }
            }
          }
        }
    }
}
