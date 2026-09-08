//! Kelios — Tauri shell (kz-app equivalent): hosts the Dioxus UI and drives
//! the recording engine via IPC commands. The UI process never touches video
//! frames — it only starts/stops the engine and reads stats (plan §3.1).

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;

use kelios_engine::{start, EngineConfig, EngineHandle, OutputFormat, ToggleSource};
use serde::Serialize;
use tauri::{Manager, State};
use tauri_plugin_opener::OpenerExt;

/// Infallible-from-JS command result: Tauri rejects the invoke promise on
/// `Err`, which would panic the WASM caller — so errors ride in the payload.
#[derive(Serialize)]
struct OpResult<T: Serialize> {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

impl<T: Serialize> OpResult<T> {
    fn ok(data: T) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
        }
    }
    fn err(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Serialize, Clone)]
struct AudioDeviceInfo {
    id: String,
    name: String,
}

#[derive(Serialize, Clone)]
struct AudioDeviceLists {
    outputs: Vec<AudioDeviceInfo>,
    inputs: Vec<AudioDeviceInfo>,
}

#[tauri::command]
fn list_audio_devices() -> AudioDeviceLists {
    let (outputs, inputs) = kelios_engine::list_devices();
    let map = |ds: Vec<kelios_engine::AudioDevice>| {
        ds.into_iter()
            .map(|d| AudioDeviceInfo {
                id: d.id,
                name: d.name,
            })
            .collect()
    };
    AudioDeviceLists {
        outputs: map(outputs),
        inputs: map(inputs),
    }
}

#[derive(Serialize, Clone)]
struct CameraDeviceInfo {
    id: String,
    name: String,
}

#[tauri::command]
fn list_cameras() -> Vec<CameraDeviceInfo> {
    kelios_engine::list_cameras()
        .into_iter()
        .map(|d| CameraDeviceInfo {
            id: d.id,
            name: d.name,
        })
        .collect()
}

#[derive(Default)]
struct AppState(
    Mutex<Option<EngineHandle>>,
    Mutex<Option<CamPreview>>,
    Mutex<MicMeterState>,
    Mutex<BubbleState>,
);

struct BubbleState {
    size_index: usize,
    circle: bool,
    controls_visible: bool,
}

impl Default for BubbleState {
    fn default() -> Self {
        Self {
            size_index: 1,
            circle: true,
            controls_visible: true,
        }
    }
}

#[derive(Default)]
struct MicMeterState {
    enabled: bool,
    device: Option<String>,
    handle: Option<kelios_engine::MicMeterHandle>,
}

impl MicMeterState {
    fn configure(
        &mut self,
        enabled: bool,
        device: Option<String>,
        can_run: bool,
    ) -> Result<(), String> {
        if self.enabled == enabled && self.device == device {
            if enabled && can_run && self.handle.is_none() {
                self.resume()?;
            }
            return Ok(());
        }
        self.pause();
        self.enabled = enabled;
        self.device = device;
        if enabled && can_run {
            self.resume()?;
        }
        Ok(())
    }

    fn pause(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.stop();
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        if self.enabled && self.handle.is_none() {
            self.handle = Some(
                kelios_engine::spawn_mic_meter(self.device.clone())
                    .map_err(|err| format!("could not start microphone meter: {err:#}"))?,
            );
        }
        Ok(())
    }

    fn level(&self) -> f32 {
        self.handle.as_ref().map_or(0.0, |handle| handle.level())
    }
}

/// A live camera preview owned by the settings UI (not the recorder).
/// The engine opens its own reader on record, so preview stops first.
struct CamPreview {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    slot: kelios_cam::CamSlot,
    /// Normalized device key ("default" or endpoint ID).
    device: String,
}

impl CamPreview {
    fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Serialize, Clone)]
struct StartInfo {
    width: u32,
    height: u32,
    out_dir: String,
    recording_name: String,
    fps: u32,
}

#[derive(Serialize, Clone)]
struct DoneInfo {
    output_path: String,
    format: String,
    frames_written: u64,
    backend: String,
    fps: u32,
    duration_s: f64,
    audio: bool,
}

#[derive(Serialize, Clone)]
struct StatusInfo {
    recording: bool,
    fps: u32,
    elapsed_ms: u64,
    frames_captured: u64,
    frames_encoded: u64,
    frames_dropped: u64,
    zoom_active: bool,
    zoom_scale: f32,
    zoom_preset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn default_out_dir(app: &tauri::AppHandle) -> std::path::PathBuf {
    app.path()
        .video_dir()
        .or_else(|_| app.path().document_dir())
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default())
        .join("Kelios Recordings")
}

#[tauri::command]
fn start_recording(
    format: String,
    fps: Option<String>,
    idle_zoom: Option<bool>,
    mic: Option<bool>,
    system: Option<bool>,
    mic_device: Option<String>,
    system_device: Option<String>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> OpResult<StartInfo> {
    let mut guard = state.0.lock().unwrap();
    if guard.is_some() {
        return OpResult::err("already recording");
    }
    // NOTE: the camera preview (if any) intentionally keeps running: the
    // floating bubble stays up during the recording and the engine never
    // opens the camera itself, so there is no exclusivity conflict.
    let format = match format.as_str() {
        "mp4" => OutputFormat::Mp4,
        "mkv" => OutputFormat::Mkv,
        other => return OpResult::err(format!("unknown format: {other}")),
    };
    // "auto" (the default) paces the recording at what the device can do:
    // the display's refresh rate, capped on the software-encoder fallback.
    let fps = match fps.as_deref() {
        None | Some("auto") => kelios_engine::recommended_fps(),
        Some("24") => 24,
        Some("30") => 30,
        Some("60") => 60,
        Some(other) => return OpResult::err(format!("unknown fps: {other}")),
    };
    let recording_name = format!(
        "kelios-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    );
    let out_dir = default_out_dir(&app);
    let config = EngineConfig {
        fps,
        out_dir: out_dir.clone(),
        recording_name: recording_name.clone(),
        format,
        // While zoomed: idle mouse for 3s → smooth zoom out; movement → in.
        idle_zoomout_ms: if idle_zoom.unwrap_or(true) { 3000 } else { 0 },
        transition_ms: 250.0,
        follow_smoothing: 0.25,
        dead_zone_px: 20.0,
        audio_mic: mic.unwrap_or(true),
        audio_system: system.unwrap_or(true),
        // Empty selection = Windows default; stale IDs fall back too.
        audio_mic_device: mic_device.filter(|s| !s.is_empty()),
        audio_system_device: system_device.filter(|s| !s.is_empty()),
        // Bubble mode: the floating bubble (captured naturally by the
        // screen recorder) is the camera feature, so the engine bakes
        // no PiP of its own.
        camera: None,
        toggles: ToggleSource::Hotkeys,
    };
    // The recorder publishes a level from its own microphone stream. Pause
    // the idle preview meter so the same endpoint is never opened twice.
    state.2.lock().unwrap().pause();
    // Remove the controller before capture starts so it can never appear in
    // the recording. The preview itself remains visible and draggable.
    set_bubble_controls_visible(&app, &state, false);
    match start(config) {
        Ok(handle) => {
            let effective_fps = handle.fps;
            *guard = Some(handle);
            // Exact monitor size is not yet exposed by the engine handle;
            // the spike binary is the M0 acceptance vehicle for sizing.
            OpResult::ok(StartInfo {
                width: 0,
                height: 0,
                out_dir: out_dir.to_string_lossy().into_owned(),
                recording_name,
                fps: effective_fps,
            })
        }
        Err(err) => {
            set_bubble_controls_visible(&app, &state, true);
            let _ = state.2.lock().unwrap().resume();
            OpResult::err(format!("failed to start recording: {err:#}"))
        }
    }
}

#[tauri::command]
fn stop_recording(app: tauri::AppHandle, state: State<AppState>) -> OpResult<DoneInfo> {
    let handle = state.0.lock().unwrap().take();
    let result = match handle {
        Some(handle) => match handle.stop() {
            Ok(output) => OpResult::ok(DoneInfo {
                output_path: output.output_path.to_string_lossy().into_owned(),
                format: output.format.to_string(),
                frames_written: output.frames_written,
                backend: output.backend.to_string(),
                fps: output.fps,
                duration_s: output.duration_s,
                audio: output.has_audio,
            }),
            Err(err) => OpResult::err(format!("recording failed: {err:#}")),
        },
        None => OpResult::err("not recording"),
    };
    set_bubble_controls_visible(&app, &state, true);
    let _ = state.2.lock().unwrap().resume();
    result
}

#[tauri::command]
fn open_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    match app.opener().open_path(path, None::<&str>) {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not open file: {err}")),
    }
}

#[tauri::command]
fn reveal_recording(path: String, app: tauri::AppHandle) -> OpResult<()> {
    match app.opener().reveal_item_in_dir(path) {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not open folder: {err}")),
    }
}

/// Starts/stops the persistent settings meter, replacing its worker only when
/// the selected endpoint changes. During recording the desired configuration
/// is retained but the separate preview stream remains paused.
#[tauri::command]
async fn configure_mic_meter(
    enabled: bool,
    device: Option<String>,
    app: tauri::AppHandle,
) -> OpResult<()> {
    let state: State<AppState> = app.state();
    let recording = state.0.lock().unwrap().is_some();
    let device = device.filter(|value| !value.is_empty());
    let configured = state
        .2
        .lock()
        .unwrap()
        .configure(enabled, device, !recording);
    match configured {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(err),
    }
}

/// Lock-free cached read; never opens a device or waits for audio packets.
#[tauri::command]
fn get_mic_level(state: State<AppState>) -> f32 {
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        kelios_engine::load_audio_level(&handle.mic_level)
    } else {
        state.2.lock().unwrap().level()
    }
}

/// Starts the settings camera preview (replaces any running one for a
/// different device). Empty/`__default__` means the default camera.
#[tauri::command]
fn start_camera_preview(device: Option<String>, state: State<AppState>) -> OpResult<()> {
    start_preview_inner(&state, normalized_device(device))
}

/// Releases the settings camera preview, if any.
#[tauri::command]
fn stop_camera_preview(state: State<AppState>) -> OpResult<()> {
    stop_preview_inner(&state);
    OpResult::ok(())
}

/// `None`/empty/`__default__` device selections all mean the default camera.
fn normalized_device(device: Option<String>) -> Option<String> {
    device.filter(|s| !s.is_empty() && s != "__default__")
}

fn start_preview_inner(state: &State<AppState>, device: Option<String>) -> OpResult<()> {
    let key = device.clone().unwrap_or_else(|| String::from("default"));
    let mut guard = state.1.lock().unwrap();
    if guard.as_ref().is_some_and(|p| p.device == key) {
        return OpResult::ok(());
    }
    if let Some(prev) = guard.take() {
        prev.shutdown();
    }
    let slot: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    match kelios_cam::spawn_camera_capture(
        kelios_cam::CamRequest {
            device_id: device,
            // One high-quality 16:9 feed serves every window size and shape.
            // CSS object-fit center-crops it for the circle without restarting
            // the physical camera.
            target_width: 480,
            target_height: 270,
            mirror: false,
            prefer_encoded: false,
        },
        slot.clone(),
        stop.clone(),
    ) {
        Some(join) => {
            *guard = Some(CamPreview {
                stop,
                join: Some(join),
                slot,
                device: key,
            });
            OpResult::ok(())
        }
        None => OpResult::err(String::from("could not start camera preview")),
    }
}

fn stop_preview_inner(state: &State<AppState>) {
    if let Some(prev) = state.1.lock().unwrap().take() {
        prev.shutdown();
    }
}

/// Logical widths for the small, medium, and large camera preview.
const CIRCLE_SIZES: [f64; 3] = [180.0, 240.0, 320.0];
const RECTANGLE_SIZES: [f64; 3] = [240.0, 320.0, 480.0];
const BUBBLE_CONTROLLER_HEIGHT: f64 = 52.0;

#[derive(Serialize)]
struct BubbleAppearance {
    circle: bool,
    size_index: usize,
    width: u32,
    height: u32,
}

fn bubble_dimensions(size_index: usize, circle: bool) -> (f64, f64) {
    let index = size_index.min(CIRCLE_SIZES.len() - 1);
    if circle {
        let diameter = CIRCLE_SIZES[index];
        (diameter, diameter)
    } else {
        let width = RECTANGLE_SIZES[index];
        (width, width * 9.0 / 16.0)
    }
}

fn bubble_window_dimensions(state: &BubbleState) -> (f64, f64) {
    let (width, preview_height) = bubble_dimensions(state.size_index, state.circle);
    let controller_height = if state.controls_visible {
        BUBBLE_CONTROLLER_HEIGHT
    } else {
        0.0
    };
    (width, preview_height + controller_height)
}

fn bubble_appearance(state: &BubbleState) -> BubbleAppearance {
    let index = state.size_index.min(CIRCLE_SIZES.len() - 1);
    let (width, height) = bubble_dimensions(index, state.circle);
    BubbleAppearance {
        circle: state.circle,
        size_index: index,
        width: width.round() as u32,
        height: height.round() as u32,
    }
}

#[cfg(test)]
mod bubble_tests {
    use super::*;

    #[test]
    fn circle_sizes_are_square() {
        for index in 0..CIRCLE_SIZES.len() {
            let (width, height) = bubble_dimensions(index, true);
            assert_eq!(width, height);
            assert_eq!(width, CIRCLE_SIZES[index]);
        }
    }

    #[test]
    fn rectangle_sizes_are_sixteen_by_nine() {
        for index in 0..RECTANGLE_SIZES.len() {
            let (width, height) = bubble_dimensions(index, false);
            assert_eq!(width, RECTANGLE_SIZES[index]);
            assert!((width / height - 16.0 / 9.0).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn controls_live_below_the_preview_only_while_idle() {
        let mut state = BubbleState::default();
        let (_, preview_height) = bubble_dimensions(state.size_index, state.circle);
        assert_eq!(
            bubble_window_dimensions(&state).1,
            preview_height + BUBBLE_CONTROLLER_HEIGHT
        );
        state.controls_visible = false;
        assert_eq!(bubble_window_dimensions(&state).1, preview_height);
    }
}

/// Primary-monitor work area (excludes the taskbar) in physical px:
/// (origin_x, origin_y, width, height). Falls back to the full primary
/// monitor when the query fails.
fn work_area() -> (i32, i32, u32, u32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY},
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcWork;
            return (
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            );
        }
    }
    (0, 0, 1920, 1040)
}

/// Work area for whichever monitor contains (or is nearest to) a physical
/// screen point. This keeps resizing usable after dragging to another monitor.
fn work_area_near(x: i32, y: i32) -> (i32, i32, u32, u32) {
    use windows::Win32::{
        Foundation::POINT,
        Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let r = info.rcWork;
            return (
                r.left,
                r.top,
                (r.right - r.left).max(0) as u32,
                (r.bottom - r.top).max(0) as u32,
            );
        }
    }
    work_area()
}

/// Shows the camera bubble at the configured corner of the primary
/// monitor's work area, so it sits above the taskbar instead of behind
/// it. The screen recorder captures it naturally (Loom-style), so the
/// engine bakes no PiP while the bubble is up.
fn show_bubble(app: &tauri::AppHandle, corner: &str, width: f64, height: f64) {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return;
    };
    let scale = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0)
        .max(0.5);
    let (ox, oy, ow, oh) = work_area();
    let (x0, y0, w, h) = (
        ox as f64 / scale,
        oy as f64 / scale,
        ow as f64 / scale,
        oh as f64 / scale,
    );
    let m = 24.0;
    let (x, y) = match corner {
        "tl" => (x0 + m, y0 + m),
        "tr" => (x0 + w - width - m, y0 + m),
        "bl" => (x0 + m, y0 + h - height - m),
        _ => (x0 + w - width - m, y0 + h - height - m),
    };
    let _ = win.set_size(tauri::Size::Logical(tauri::LogicalSize { width, height }));
    let _ = win.set_position(tauri::Position::Logical(tauri::LogicalPosition {
        x: x.max(0.0),
        y: y.max(0.0),
    }));
    let _ = win.show();
}

fn hide_bubble(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("cam-bubble") {
        let _ = win.hide();
    }
}

/// Uses the Windows compositor to omit a native window from screen capture.
/// This is defense-in-depth for the CSS/native resize sequencing and also
/// keeps the Kelios settings window out of recordings.
fn set_window_capture_excluded(win: &tauri::WebviewWindow, excluded: bool) {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE},
    };
    let Ok(tauri_hwnd) = win.hwnd() else {
        return;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let affinity = if excluded {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    if unsafe { SetWindowDisplayAffinity(hwnd, affinity) }.is_err() {
        eprintln!("could not set capture affinity for window {}", win.label());
    }
}

/// Shows (and positions) the floating camera bubble. The bubble is
/// owned by the settings UI: it appears when a camera is picked and
/// stays up through recordings.
#[tauri::command]
fn show_bubble_window(
    corner: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    if app.get_webview_window("cam-bubble").is_none() {
        return OpResult::err(String::from(
            "bubble window missing — rebuild the app to pick up the new window",
        ));
    }
    let bubble = state.3.lock().unwrap();
    let (width, height) = bubble_window_dimensions(&bubble);
    drop(bubble);
    show_bubble(&app, corner.as_deref().unwrap_or("br"), width, height);
    OpResult::ok(())
}

/// Resizes the native bubble window while keeping its center fixed and inside
/// the primary monitor's work area.
fn apply_bubble_dimensions(
    win: &tauri::WebviewWindow,
    old_dimensions: (f64, f64),
    new_dimensions: (f64, f64),
) {
    if old_dimensions == new_dimensions {
        return;
    }
    let scale = win.scale_factor().unwrap_or(1.0).max(0.5);
    let current = win.outer_position().ok();
    let _ = win.set_size(tauri::Size::Logical(tauri::LogicalSize {
        width: new_dimensions.0,
        height: new_dimensions.1,
    }));
    if let Some(position) = current {
        let shift_x = ((new_dimensions.0 - old_dimensions.0) * scale * 0.5).round() as i32;
        let shift_y = ((new_dimensions.1 - old_dimensions.1) * scale * 0.5).round() as i32;
        let center_x = position.x + ((old_dimensions.0 * scale) * 0.5).round() as i32;
        let center_y = position.y + ((old_dimensions.1 * scale) * 0.5).round() as i32;
        let (ox, oy, ow, oh) = work_area_near(center_x, center_y);
        let new_width = (new_dimensions.0 * scale).round() as i32;
        let new_height = (new_dimensions.1 * scale).round() as i32;
        let max_x = (ox + ow as i32 - new_width).max(ox);
        let max_y = (oy + oh as i32 - new_height).max(oy);
        let x = (position.x - shift_x).clamp(ox, max_x);
        let y = (position.y - shift_y).clamp(oy, max_y);
        let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition { x, y }));
    }
}

/// Changes size without restarting camera capture, so it remains immediate
/// during recording.
#[tauri::command]
fn resize_camera_bubble(
    delta: i32,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<BubbleAppearance> {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return OpResult::err("camera bubble window is unavailable");
    };
    let mut bubble = state.3.lock().unwrap();
    let old_index = bubble.size_index.min(CIRCLE_SIZES.len() - 1);
    let new_index =
        (old_index as i32 + delta.signum()).clamp(0, CIRCLE_SIZES.len() as i32 - 1) as usize;
    let old_dimensions = bubble_window_dimensions(&bubble);
    bubble.size_index = new_index;
    let new_dimensions = bubble_window_dimensions(&bubble);
    let appearance = bubble_appearance(&bubble);
    drop(bubble);

    apply_bubble_dimensions(&win, old_dimensions, new_dimensions);
    OpResult::ok(appearance)
}

/// Switches between a circular center crop and a native 16:9 rectangle.
#[tauri::command]
fn toggle_camera_shape(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<BubbleAppearance> {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return OpResult::err("camera bubble window is unavailable");
    };
    let mut bubble = state.3.lock().unwrap();
    let old_dimensions = bubble_window_dimensions(&bubble);
    bubble.circle = !bubble.circle;
    let new_dimensions = bubble_window_dimensions(&bubble);
    let appearance = bubble_appearance(&bubble);
    drop(bubble);

    apply_bubble_dimensions(&win, old_dimensions, new_dimensions);
    OpResult::ok(appearance)
}

/// Adds/removes the idle controller and adjusts the transparent native window
/// before capture starts/after it ends.
fn set_bubble_controls_visible(app: &tauri::AppHandle, state: &State<AppState>, visible: bool) {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return;
    };
    let was_visible = win.is_visible().unwrap_or(false);
    // Exclude first. When recording starts, exclusion is lifted only after
    // the controller has been hidden, resized away, and repainted.
    set_window_capture_excluded(&win, true);
    let mut bubble = state.3.lock().unwrap();
    if bubble.controls_visible == visible {
        return;
    }
    let old_dimensions = bubble_window_dimensions(&bubble);
    bubble.controls_visible = visible;
    let new_dimensions = bubble_window_dimensions(&bubble);
    drop(bubble);

    let script = if visible {
        "document.documentElement.classList.remove('bubble-recording')"
    } else {
        "document.documentElement.classList.add('bubble-recording')"
    };
    if !visible && was_visible {
        let _ = win.hide();
    }
    let _ = win.eval(script);
    apply_bubble_dimensions(&win, old_dimensions, new_dimensions);
    if !visible && was_visible {
        // Give WebView one paint while hidden. Capture starts only after this
        // function returns, so the idle controller cannot leak into frame 1.
        std::thread::sleep(std::time::Duration::from_millis(34));
        let _ = win.show();
    }
    if !visible {
        set_window_capture_excluded(&win, false);
    }
}

#[tauri::command]
fn hide_bubble_window(app: tauri::AppHandle) -> OpResult<()> {
    hide_bubble(&app);
    OpResult::ok(())
}

/// Returns the latest preview as binary IPC: width/height (u32 LE), sequence
/// (u64 LE), then BGRA pixels. An empty response means no newer frame. This
/// avoids JSON, base64 expansion, and duplicate-frame transfers.
#[tauri::command]
fn get_camera_frame(after: Option<u64>, state: State<AppState>) -> tauri::ipc::Response {
    let guard = state.1.lock().unwrap();
    let frame = guard
        .as_ref()
        .and_then(|preview| preview.slot.lock().unwrap().clone());
    drop(guard);
    match frame {
        Some(frame) if !after.is_some_and(|sequence| sequence >= frame.sequence) => {
            let mut payload = Vec::with_capacity(16 + frame.data.len());
            payload.extend_from_slice(&frame.width.to_le_bytes());
            payload.extend_from_slice(&frame.height.to_le_bytes());
            payload.extend_from_slice(&frame.sequence.to_le_bytes());
            payload.extend_from_slice(&frame.data);
            tauri::ipc::Response::new(payload)
        }
        _ => tauri::ipc::Response::new(Vec::<u8>::new()),
    }
}

#[tauri::command]
fn get_status(state: State<AppState>) -> StatusInfo {
    let guard = state.0.lock().unwrap();
    match guard.as_ref() {
        Some(handle) => {
            use std::sync::atomic::Ordering;
            StatusInfo {
                recording: true,
                fps: handle.fps,
                elapsed_ms: handle.elapsed_ms(),
                frames_captured: handle.stats.frames_captured.load(Ordering::Relaxed),
                frames_encoded: handle.stats.frames_encoded.load(Ordering::Relaxed),
                frames_dropped: handle.stats.frames_dropped_capture.load(Ordering::Relaxed)
                    + handle
                        .stats
                        .frames_dropped_transform
                        .load(Ordering::Relaxed),
                zoom_active: handle.zoom.active.load(Ordering::Relaxed),
                zoom_scale: *handle.zoom.scale.lock().unwrap(),
                zoom_preset: handle.zoom.preset_id.lock().unwrap().clone(),
                error: handle.failure(),
            }
        }
        None => StatusInfo {
            recording: false,
            fps: 0,
            elapsed_ms: 0,
            frames_captured: 0,
            frames_encoded: 0,
            frames_dropped: 0,
            zoom_active: false,
            zoom_scale: 1.0,
            zoom_preset: String::from("-"),
            error: None,
        },
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .setup(|app| {
            if let Some(main) = app.get_webview_window("main") {
                set_window_capture_excluded(&main, true);
            }
            if let Some(bubble) = app.get_webview_window("cam-bubble") {
                // Idle bubble includes UI controls; recording startup lifts
                // this only after the camera-only layout is painted.
                set_window_capture_excluded(&bubble, true);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Finalize the recording on window close so the MP4 is remuxed.
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                let state: State<AppState> = window.app_handle().state();
                let mut guard = state.0.lock().unwrap();
                let handle = guard.take();
                drop(guard);
                if let Some(handle) = handle {
                    let _ = handle.stop();
                }
                state.2.lock().unwrap().pause();
                stop_preview_inner(&state);
            }
            // The hidden bubble window outlives the main window and would
            // keep the process running invisibly (locking the exe on the
            // next build), so exiting the main window exits the app.
            if window.label() == "main" {
                if let tauri::WindowEvent::Destroyed = event {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_recording,
            stop_recording,
            get_status,
            list_audio_devices,
            list_cameras,
            configure_mic_meter,
            get_mic_level,
            start_camera_preview,
            stop_camera_preview,
            get_camera_frame,
            show_bubble_window,
            resize_camera_bubble,
            toggle_camera_shape,
            hide_bubble_window,
            open_recording,
            reveal_recording
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
