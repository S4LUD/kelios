//! Kelios — Tauri shell (kz-app equivalent): hosts the Dioxus UI and drives
//! the recording engine via IPC commands. The UI process never touches video
//! frames — it only starts/stops the engine and reads stats (plan §3.1).

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::thread::JoinHandle;

use kelios_engine::{start, EngineConfig, EngineHandle, OutputFormat, ToggleSource};
use serde::Serialize;
use tauri::{Manager, State};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_notification::NotificationExt;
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

#[derive(Serialize, Clone)]
struct CaptureTargetInfo {
    id: String,
    name: String,
    kind: String,
    width: u32,
    height: u32,
    primary: bool,
}

impl From<kelios_engine::CaptureSource> for CaptureTargetInfo {
    fn from(source: kelios_engine::CaptureSource) -> Self {
        Self {
            id: source.id,
            name: source.name,
            kind: match source.kind {
                kelios_engine::CaptureSourceKind::Display => String::from("display"),
                kelios_engine::CaptureSourceKind::Window => String::from("window"),
            },
            width: source.bounds.width,
            height: source.bounds.height,
            primary: source.primary,
        }
    }
}

/// Reports the native host rather than relying on WebView user-agent parsing.
#[tauri::command]
fn get_platform() -> &'static str {
    std::env::consts::OS
}

#[tauri::command]
fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    kelios_engine::list_capture_sources()
        .into_iter()
        .map(Into::into)
        .collect()
}

/// Returns width/height (u32 LE) followed by RGBA pixels for a source card.
/// WGC initialization is serialized: opening many sessions simultaneously is
/// expensive on some GPU drivers and can make the picker itself stutter.
#[tauri::command]
async fn get_capture_target_preview(id: String) -> tauri::ipc::Response {
    static PREVIEW_CAPTURE_LOCK: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let lock = PREVIEW_CAPTURE_LOCK.get_or_init(|| Mutex::new(()));
        let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        kelios_engine::capture_source_thumbnail(&id, 320, 180)
    })
    .await;
    match result {
        Ok(Ok(frame)) => {
            let mut payload = Vec::with_capacity(8 + frame.data.len());
            payload.extend_from_slice(&frame.width.to_le_bytes());
            payload.extend_from_slice(&frame.height.to_le_bytes());
            extend_rgba_from_bgra(&mut payload, &frame.data);
            tauri::ipc::Response::new(payload)
        }
        _ => tauri::ipc::Response::new(Vec::<u8>::new()),
    }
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
    AtomicU64,
    /// Serializes camera lifecycle transitions without occupying the UI
    /// thread. Media Foundation drivers are not reliably re-entrant.
    Mutex<()>,
    /// Persistent virtual-background choice, shared with any live preview.
    kelios_cam::BackgroundSettings,
    /// Countdown value and skip flag shared with the overlay window.
    AtomicU64,
    AtomicBool,
    /// Single-consumer completion handoff from any recording control window
    /// to the main UI's in-app toast.
    Mutex<Option<DoneInfo>>,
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
    joins: Vec<JoinHandle<()>>,
    slot: kelios_cam::CamSlot,
    /// Canonical Windows symbolic-link ID for the physical camera.
    device: String,
}

impl CamPreview {
    fn shutdown(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for join in self.joins.drain(..) {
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
    separate_media: bool,
    track_count: usize,
}

#[derive(Serialize, Clone)]
struct StatusInfo {
    recording: bool,
    paused: bool,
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

#[derive(Serialize)]
struct CountdownState {
    value: u64,
    skipped: bool,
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
    capture_target: Option<String>,
    mic: Option<bool>,
    system: Option<bool>,
    mic_device: Option<String>,
    system_device: Option<String>,
    voice_processing: Option<String>,
    corner: Option<String>,
    separate_media: Option<bool>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> OpResult<StartInfo> {
    state.9.lock().unwrap().take();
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
    let voice_processing = match voice_processing.as_deref() {
        None | Some("standard") => kelios_engine::VoiceProcessing::Standard,
        Some("studio") => kelios_engine::VoiceProcessing::Studio,
        Some("off") => kelios_engine::VoiceProcessing::Off,
        Some(other) => return OpResult::err(format!("unknown voice processing mode: {other}")),
    };
    let capture_target = match resolve_capture_target_id(capture_target.as_deref()) {
        Ok(target) => target,
        Err(err) => return OpResult::err(format!("invalid capture target: {err}")),
    };
    // "auto" paces at the selected display, or the display containing the
    // selected window, then remains subject to the encoder safety fallback.
    let fps = match fps.as_deref() {
        None | Some("auto") => kelios_engine::recommended_fps_for_target(&capture_target),
        Some("24") => 24,
        Some("30") => 30,
        Some("60") => 60,
        Some(other) => return OpResult::err(format!("unknown fps: {other}")),
    };
    let captures_full_display = matches!(
        &capture_target,
        kelios_engine::CaptureTarget::Display { .. } | kelios_engine::CaptureTarget::PrimaryDisplay
    );
    let target_bounds = capture_target.desktop_bounds();
    let separate_media = separate_media.unwrap_or(false);
    let external_camera = if captures_full_display && !separate_media {
        None
    } else {
        let slot = state
            .1
            .lock()
            .unwrap()
            .as_ref()
            .map(|preview| preview.slot.clone());
        slot.map(|slot| {
            let bubble = state.3.lock().unwrap();
            let (pip_width, _) = bubble_dimensions(bubble.size_index, bubble.circle);
            let bubble_window = app.get_webview_window("cam-bubble");
            let scale = bubble_window
                .as_ref()
                .and_then(|window| window.scale_factor().ok())
                .unwrap_or(1.0)
                .max(0.5);
            let placement = bubble_window
                .and_then(|window| window.outer_position().ok())
                .map(|position| kelios_engine::CameraPlacement::Absolute {
                    x: position.x - target_bounds.x,
                    y: position.y - target_bounds.y,
                })
                .unwrap_or_else(|| {
                    kelios_engine::CameraPlacement::Corner(match corner.as_deref() {
                        Some("tl") => kelios_engine::PipCorner::TopLeft,
                        Some("tr") => kelios_engine::PipCorner::TopRight,
                        Some("bl") => kelios_engine::PipCorner::BottomLeft,
                        Some("auto") => kelios_engine::PipCorner::Auto,
                        _ => kelios_engine::PipCorner::BottomRight,
                    })
                });
            kelios_engine::ExternalCameraConfig {
                slot,
                pip_width: (pip_width * scale).round().max(64.0) as u32,
                placement,
                circle: bubble.circle,
            }
        })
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
        capture_target,
        out_dir: out_dir.clone(),
        recording_name: recording_name.clone(),
        format,
        separate_media,
        transition_ms: 250.0,
        follow_smoothing: 0.25,
        dead_zone_px: 20.0,
        audio_mic: mic.unwrap_or(true),
        audio_system: system.unwrap_or(true),
        // Empty selection = Windows default; stale IDs fall back too.
        audio_mic_device: mic_device.filter(|s| !s.is_empty()),
        audio_system_device: system_device.filter(|s| !s.is_empty()),
        voice_processing,
        // Bubble mode: the floating bubble (captured naturally by the
        // screen recorder) is the camera feature, so the engine bakes
        // no PiP of its own.
        camera: None,
        external_camera,
        toggles: ToggleSource::Hotkeys,
    };
    // The recorder publishes a level from its own microphone stream. Pause
    // the idle preview meter so the same endpoint is never opened twice.
    state.2.lock().unwrap().pause();
    // Remove the controller before capture starts so it can never appear in
    // the recording. The preview itself remains visible and draggable.
    set_bubble_controls_visible(&app, &state, false);
    if !captures_full_display || separate_media {
        // Window capture composites the shared feed in combined mode.
        // Separate-media mode always excludes the visible bubble because the
        // engine writes that same feed to its own clean camera track.
        if let Some(bubble) = app.get_webview_window("cam-bubble") {
            set_window_capture_excluded(&bubble, true);
        }
    }
    match start(config) {
        Ok(handle) => {
            let effective_fps = handle.fps;
            *guard = Some(handle);
            show_recording_controls(&app);
            minimize_main_for_recording(&app);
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
                separate_media: output.separate_media,
                track_count: output.track_count,
            }),
            Err(err) => OpResult::err(format!("recording failed: {err:#}")),
        },
        None => OpResult::err("not recording"),
    };
    set_bubble_controls_visible(&app, &state, true);
    let _ = state.2.lock().unwrap().resume();
    if let Some(controls) = app.get_webview_window("recording-controls") {
        let _ = controls.hide();
    }
    restore_main_after_recording(&app);
    if let Some(info) = result.data.as_ref() {
        *state.9.lock().unwrap() = Some(info.clone());
        notify_recording_complete(&app, info);
    }
    result
}

#[tauri::command]
fn take_completed_recording(state: State<AppState>) -> Option<DoneInfo> {
    let mut completed = state.9.lock().unwrap();
    completed.take()
}

fn notify_recording_complete(app: &tauri::AppHandle, info: &DoneInfo) {
    let saved_name = std::path::Path::new(&info.output_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Kelios recording");
    let total_seconds = info.duration_s.max(0.0).round() as u64;
    let duration = format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60);
    let body = if info.separate_media {
        format!(
            "Saved {} synchronized tracks in {saved_name} · {duration}",
            info.track_count
        )
    } else {
        format!("Saved {saved_name} · {duration}")
    };
    if let Err(err) = show_system_notification(app, "Recording complete", &body) {
        // Notification delivery is best-effort and must never turn a
        // successfully finalized recording into a reported failure.
        eprintln!("could not show recording notification: {err}");
    }
}

#[cfg(target_os = "windows")]
const KELIOS_APP_USER_MODEL_ID: &str = "com.s4lud.kelios";

#[cfg(target_os = "windows")]
fn register_windows_notification_identity() -> Result<(), String> {
    let key = windows_registry::CURRENT_USER
        .create(format!(
            r"SOFTWARE\Classes\AppUserModelId\{KELIOS_APP_USER_MODEL_ID}"
        ))
        .map_err(|err| err.to_string())?;
    key.set_string("DisplayName", "Kelios")
        .map_err(|err| err.to_string())?;
    key.set_string("IconBackgroundColor", "0")
        .map_err(|err| err.to_string())?;
    if let Ok(executable) = std::env::current_exe() {
        key.set_string("IconUri", executable.to_string_lossy())
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn show_system_notification(
    _app: &tauri::AppHandle,
    title: &str,
    body: &str,
) -> Result<(), String> {
    tauri_winrt_notification::Toast::new(KELIOS_APP_USER_MODEL_ID)
        .title(title)
        .text1(body)
        .show()
        .map_err(|err| err.to_string())
}

#[cfg(not(target_os = "windows"))]
fn show_system_notification(app: &tauri::AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|err| err.to_string())
}

/// Keep the settings window out of the user's way and out of Alt+Tab/taskbar
/// while a recording is active. The dedicated capture-excluded controls remain
/// available, so the session can always be paused or stopped.
fn minimize_main_for_recording(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.set_skip_taskbar(true);
    let _ = window.minimize();
}

/// Restore the normal application presence after every explicit stop,
/// including encoder failures surfaced while finalizing the recording.
fn restore_main_after_recording(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.set_skip_taskbar(false);
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn show_recording_controls(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("recording-controls") else {
        return;
    };
    let monitor = app
        .get_webview_window("main")
        .and_then(|main| main.current_monitor().ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let (x, y, width, height) = monitor
        .as_ref()
        .map(|monitor| {
            let work_area = monitor.work_area();
            (
                work_area.position.x,
                work_area.position.y,
                work_area.size.width,
                work_area.size.height,
            )
        })
        .unwrap_or_else(work_area);
    let control_size = window
        .outer_size()
        .unwrap_or_else(|_| tauri::PhysicalSize::new(300, 64));
    let _ = window.set_position(tauri::PhysicalPosition::new(
        x + (width as i32 - control_size.width as i32) / 2,
        y + height as i32 - control_size.height as i32 - 24,
    ));
    set_window_capture_excluded(&window, true);
    let _ = window.show();
}

#[tauri::command]
fn start_recording_controls_drag(app: tauri::AppHandle) -> OpResult<()> {
    let Some(window) = app.get_webview_window("recording-controls") else {
        return OpResult::err("recording controls unavailable");
    };
    match window.start_dragging() {
        Ok(()) => OpResult::ok(()),
        Err(err) => OpResult::err(format!("could not move recording controls: {err}")),
    }
}

#[tauri::command]
fn show_countdown_overlay(
    value: u64,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let bounds = app
        .get_webview_window("main")
        .and_then(|window| window.current_monitor().ok().flatten())
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            (position.x, position.y, size.width, size.height)
        })
        .unwrap_or_else(|| monitor_bounds_near(0, 0));
    state.7.store(value, Ordering::Release);
    if value == 3 {
        state.8.store(false, Ordering::Release);
    }
    let Some(window) = app.get_webview_window("countdown-overlay") else {
        return OpResult::err("countdown overlay unavailable");
    };
    let _ = window.set_position(tauri::PhysicalPosition::new(bounds.0, bounds.1));
    let _ = window.set_size(tauri::PhysicalSize::new(bounds.2, bounds.3));
    configure_countdown_overlay(&window);
    set_window_capture_excluded(&window, true);
    let _ = window.show();
    let _ = window.set_focus();
    OpResult::ok(())
}

#[tauri::command]
fn hide_countdown_overlay(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.7.store(0, Ordering::Release);
    if let Some(window) = app.get_webview_window("countdown-overlay") {
        let _ = window.hide();
    }
    OpResult::ok(())
}

#[tauri::command]
fn skip_countdown(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.8.store(true, Ordering::Release);
    hide_countdown_overlay(app, state)
}

#[tauri::command]
fn get_countdown_state(state: State<AppState>) -> CountdownState {
    CountdownState {
        value: state.7.load(Ordering::Acquire),
        skipped: state.8.load(Ordering::Acquire),
    }
}

#[tauri::command]
fn pause_recording(state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    match guard.as_mut() {
        Some(handle) => {
            handle.pause();
            OpResult::ok(())
        }
        None => OpResult::err("not recording"),
    }
}

#[tauri::command]
fn resume_recording(state: State<AppState>) -> OpResult<()> {
    let mut guard = state.0.lock().unwrap();
    match guard.as_mut() {
        Some(handle) => {
            handle.resume();
            OpResult::ok(())
        }
        None => OpResult::err("not recording"),
    }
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

/// Starts the settings camera preview. Device discovery, first-frame waiting,
/// and any driver teardown run on a blocking worker, never Tauri's IPC/UI
/// thread. Empty/`__default__` resolves to the first physical camera's stable
/// symbolic-link ID, so selecting that same camera explicitly is a no-op.
#[tauri::command]
async fn start_camera_preview(device: Option<String>, app: tauri::AppHandle) -> OpResult<()> {
    let generation = {
        let state: State<AppState> = app.state();
        state.4.fetch_add(1, Ordering::AcqRel) + 1
    };
    match tauri::async_runtime::spawn_blocking(move || {
        let state: State<AppState> = app.state();
        let _transition = state.5.lock().unwrap();
        if state.4.load(Ordering::Acquire) != generation {
            return OpResult::ok(());
        }
        let device = match canonical_camera_id(normalized_device(device)) {
            Ok(device) => device,
            Err(error) => return OpResult::err(error),
        };
        start_preview_inner(&state, device, generation)
    })
    .await
    {
        Ok(result) => result,
        Err(err) => OpResult::err(format!("camera switch worker failed: {err}")),
    }
}

/// Hides immediately in the UI, but retains the physical camera briefly so a
/// quick Off -> On toggle does not pay the slow Windows driver teardown/open
/// cycle. The generation makes the delayed release safely cancellable.
#[tauri::command]
fn stop_camera_preview(app: tauri::AppHandle) -> OpResult<()> {
    const CAMERA_WARM_STANDBY: std::time::Duration = std::time::Duration::from_secs(5);

    let state: State<AppState> = app.state();
    let generation = state.4.fetch_add(1, Ordering::AcqRel) + 1;
    let spawn_result = std::thread::Builder::new()
        .name(String::from("kelios-camera-standby"))
        .spawn(move || {
            std::thread::sleep(CAMERA_WARM_STANDBY);
            let state: State<AppState> = app.state();
            let _transition = state.5.lock().unwrap();
            if state.4.load(Ordering::Acquire) == generation {
                stop_preview_inner(&state);
            }
        });
    if let Err(err) = spawn_result {
        return OpResult::err(format!("could not schedule camera release: {err}"));
    }
    OpResult::ok(())
}

/// `None`/empty/`__default__` device selections all request the default camera.
fn normalized_device(device: Option<String>) -> Option<String> {
    device.filter(|s| !s.is_empty() && s != "__default__")
}

fn canonical_camera_id(requested: Option<String>) -> Result<String, String> {
    let devices = kelios_engine::list_cameras();
    select_camera_id(requested.as_deref(), &devices)
}

fn select_camera_id(
    requested: Option<&str>,
    devices: &[kelios_engine::CameraDevice],
) -> Result<String, String> {
    if devices.is_empty() {
        return Err(String::from("no camera is available"));
    }

    match requested {
        Some(requested) => devices
            .iter()
            .find(|device| device.id.eq_ignore_ascii_case(&requested))
            .map(|device| device.id.clone())
            .ok_or_else(|| String::from("the selected camera is no longer available")),
        None => Ok(devices[0].id.clone()),
    }
}

fn start_preview_inner(state: &State<AppState>, device: String, generation: u64) -> OpResult<()> {
    if state
        .1
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|preview| preview.device.eq_ignore_ascii_case(&device))
    {
        return OpResult::ok(());
    }

    let raw: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
    let slot: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
    let stop = Arc::new(AtomicBool::new(false));
    let Some(capture_join) = kelios_cam::spawn_camera_capture(
        kelios_cam::CamRequest {
            device_id: Some(device.clone()),
            // One high-quality 16:9 feed serves every window size and shape.
            // CSS object-fit center-crops it for the circle without restarting
            // the physical camera.
            target_width: 480,
            target_height: 270,
            mirror: false,
            prefer_encoded: false,
        },
        raw.clone(),
        stop.clone(),
    ) else {
        return OpResult::err(String::from("could not start camera preview"));
    };

    let mut joins = vec![capture_join];
    match kelios_cam::spawn_background_pipeline(raw, slot.clone(), state.6.clone(), stop.clone()) {
        Ok(mut background_joins) => joins.append(&mut background_joins),
        Err(err) => {
            stop.store(true, Ordering::Release);
            for join in joins {
                let _ = join.join();
            }
            return OpResult::err(format!("could not start camera effects: {err:#}"));
        }
    }

    let candidate = CamPreview {
        stop,
        joins,
        slot,
        device,
    };

    // Keep showing the current camera until the replacement has produced a
    // real frame. This avoids blanking/flicker and detects busy or broken
    // devices instead of reporting success merely because a thread spawned.
    const FIRST_FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);
    let deadline = std::time::Instant::now() + FIRST_FRAME_TIMEOUT;
    loop {
        if state.4.load(Ordering::Acquire) != generation {
            retire_preview(candidate);
            return OpResult::ok(());
        }
        if candidate.slot.lock().unwrap().is_some() {
            break;
        }
        if candidate.joins.first().is_some_and(JoinHandle::is_finished) {
            retire_preview(candidate);
            return OpResult::err(String::from(
                "the selected camera could not start; it may be busy",
            ));
        }
        if std::time::Instant::now() >= deadline {
            retire_preview(candidate);
            return OpResult::err(String::from(
                "the selected camera did not deliver a frame within 6 seconds",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    let previous = state.1.lock().unwrap().replace(candidate);
    if let Some(previous) = previous {
        retire_preview(previous);
    }
    OpResult::ok(())
}

/// Requests shutdown immediately, then reaps the potentially slow driver
/// thread away from both the UI and the serialized transition worker.
fn retire_preview(mut preview: CamPreview) {
    preview.stop.store(true, Ordering::Release);
    let _ = std::thread::Builder::new()
        .name(String::from("kelios-camera-retire"))
        .spawn(move || {
            for join in preview.joins.drain(..) {
                let _ = join.join();
            }
        });
}

#[tauri::command]
fn set_camera_background(kind: String, state: State<AppState>) -> OpResult<String> {
    let effect = match kind.as_str() {
        "none" => kelios_cam::BackgroundEffect::None,
        "blur" => kelios_cam::BackgroundEffect::Blur,
        "color" => kelios_cam::BackgroundEffect::Color([77, 66, 145]),
        other => return OpResult::err(format!("unknown camera background: {other}")),
    };
    *state.6.write().unwrap() = effect;
    OpResult::ok(kind)
}

/// Opens a native, filtered file picker and decodes the image away from the
/// UI thread. The previous effect stays active if the user cancels or loading
/// fails.
#[tauri::command]
async fn choose_camera_background(app: tauri::AppHandle) -> OpResult<String> {
    match tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose camera background")
            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
            .pick_file()
        else {
            return OpResult::ok(String::new());
        };
        let image = match kelios_cam::load_background_image(&path) {
            Ok(image) => image,
            Err(err) => return OpResult::err(format!("could not load background: {err:#}")),
        };
        let state: State<AppState> = app.state();
        *state.6.write().unwrap() = kelios_cam::BackgroundEffect::Image(image);
        OpResult::ok(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        )
    })
    .await
    {
        Ok(result) => result,
        Err(err) => OpResult::err(format!("background picker failed: {err}")),
    }
}

fn stop_preview_inner(state: &State<AppState>) {
    let preview = state.1.lock().unwrap().take();
    if let Some(prev) = preview {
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

    #[test]
    fn default_and_explicit_first_camera_have_the_same_identity() {
        let devices = vec![
            kelios_engine::CameraDevice {
                id: String::from("camera-a"),
                name: String::from("Camera A"),
            },
            kelios_engine::CameraDevice {
                id: String::from("camera-b"),
                name: String::from("Camera B"),
            },
        ];
        let default_id = select_camera_id(None, &devices).unwrap();
        let explicit_id = select_camera_id(Some("CAMERA-A"), &devices).unwrap();
        assert_eq!(default_id, explicit_id);
    }

    #[test]
    fn unavailable_explicit_camera_is_rejected() {
        let devices = vec![kelios_engine::CameraDevice {
            id: String::from("camera-a"),
            name: String::from("Camera A"),
        }];
        assert!(select_camera_id(Some("camera-b"), &devices).is_err());
    }

    #[test]
    fn browser_frame_conversion_swaps_only_red_and_blue() {
        let mut rgba = Vec::new();
        extend_rgba_from_bgra(&mut rgba, &[3, 2, 1, 255, 30, 20, 10, 128]);
        assert_eq!(rgba, [1, 2, 3, 255, 10, 20, 30, 128]);
    }
}

/// Primary-monitor work area (excludes the taskbar) in physical px:
/// (origin_x, origin_y, width, height). Falls back to the full primary
/// monitor when the query fails.
#[cfg(target_os = "windows")]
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

#[cfg(not(target_os = "windows"))]
fn work_area() -> (i32, i32, u32, u32) {
    // Tauri monitor geometry is used by callers for scale; this conservative
    // fallback is replaced by the nearest-monitor values during interaction.
    (0, 0, 1920, 1080)
}

/// Work area for whichever monitor contains (or is nearest to) a physical
/// screen point. This keeps resizing usable after dragging to another monitor.
#[cfg(target_os = "windows")]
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

/// Full physical bounds for the monitor nearest a desktop point. Unlike the
/// work-area helper this includes the taskbar, which is intentional for the
/// pre-recording screen cover.
#[cfg(target_os = "windows")]
fn monitor_bounds_near(x: i32, y: i32) -> (i32, i32, u32, u32) {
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
            let r = info.rcMonitor;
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

#[cfg(not(target_os = "windows"))]
fn monitor_bounds_near(_x: i32, _y: i32) -> (i32, i32, u32, u32) {
    work_area()
}

fn resolve_capture_target_id(id: Option<&str>) -> Result<kelios_engine::CaptureTarget, String> {
    let Some(id) = id.filter(|id| !id.is_empty()) else {
        return Err(String::from("choose a display or application window"));
    };
    kelios_engine::resolve_capture_target(Some(id)).map_err(|err| format!("{err:#}"))
}

/// Shows the camera bubble at the configured corner of the primary
/// monitor's work area, so it sits above the taskbar instead of behind
/// it. The screen recorder captures it naturally (Loom-style), so the
/// engine bakes no PiP while the bubble is up.
fn show_bubble(app: &tauri::AppHandle, corner: &str, width: f64, height: f64) {
    let Some(win) = app.get_webview_window("cam-bubble") else {
        return;
    };
    let monitor = app.primary_monitor().ok().flatten();
    let scale = monitor
        .as_ref()
        .map(|monitor| monitor.scale_factor())
        .unwrap_or(1.0)
        .max(0.5);
    #[cfg(target_os = "windows")]
    let (x0, y0, w, h) = work_area();
    #[cfg(not(target_os = "windows"))]
    let (x0, y0, w, h) = monitor
        .as_ref()
        .map(|monitor| {
            let work_area = monitor.work_area();
            (
                work_area.position.x,
                work_area.position.y,
                work_area.size.width,
                work_area.size.height,
            )
        })
        .unwrap_or_else(work_area);
    let width = (width * scale).round();
    let height = (height * scale).round();
    let m = (24.0 * scale).round();
    let (x0, y0, w, h) = (x0 as f64, y0 as f64, w as f64, h as f64);
    let (x, y) = match corner {
        "tl" => (x0 + m, y0 + m),
        "tr" => (x0 + w - width - m, y0 + m),
        "bl" => (x0 + m, y0 + h - height - m),
        _ => (x0 + w - width - m, y0 + h - height - m),
    };
    let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
        width: width as u32,
        height: height as u32,
    }));
    let _ = win.set_position(tauri::Position::Physical(tauri::PhysicalPosition {
        x: x.round() as i32,
        y: y.round() as i32,
    }));
    let _ = win.show();
}

fn hide_bubble(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("cam-bubble") {
        let _ = win.hide();
    }
}

/// Applies transparency to both the webview and its native host window.
/// Tauri's static `transparent`/`shadow` flags are sufficient on Windows,
/// while AppKit may otherwise retain an opaque backing surface and recompute
/// a shadow after a borderless window is resized.
fn configure_floating_window(win: &tauri::WebviewWindow) {
    let _ = win.set_background_color(Some(tauri::window::Color(0, 0, 0, 0)));
    let _ = win.set_shadow(false);

    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWindow;

        let Ok(pointer) = win.ns_window() else {
            return;
        };
        if pointer.is_null() {
            return;
        }
        let window = unsafe { &*pointer.cast::<NSWindow>() };
        window.setOpaque(false);
        window.setHasShadow(false);
    }
}

/// Places the brief countdown above macOS system UI. `alwaysOnTop` maps to a
/// floating AppKit level, which remains below the menu bar and Dock even when
/// the window itself spans the monitor's complete bounds.
#[cfg(target_os = "macos")]
fn configure_countdown_overlay(win: &tauri::WebviewWindow) {
    use objc2_app_kit::{NSScreenSaverWindowLevel, NSWindow};

    let Ok(pointer) = win.ns_window() else {
        return;
    };
    if pointer.is_null() {
        return;
    }
    let window = unsafe { &*pointer.cast::<NSWindow>() };
    window.setLevel(NSScreenSaverWindowLevel);
}

#[cfg(not(target_os = "macos"))]
fn configure_countdown_overlay(_win: &tauri::WebviewWindow) {}

/// Uses the Windows compositor to omit a native window from screen capture.
/// This is defense-in-depth for the CSS/native resize sequencing and also
/// keeps the Kelios settings window out of recordings.
#[cfg(target_os = "windows")]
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

#[cfg(target_os = "macos")]
fn set_window_capture_excluded(win: &tauri::WebviewWindow, excluded: bool) {
    use objc2_app_kit::{NSWindow, NSWindowSharingType};

    let Ok(pointer) = win.ns_window() else {
        return;
    };
    if pointer.is_null() {
        return;
    }
    let window = unsafe { &*pointer.cast::<NSWindow>() };
    window.setSharingType(if excluded {
        NSWindowSharingType::None
    } else {
        NSWindowSharingType::ReadOnly
    });
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn set_window_capture_excluded(_win: &tauri::WebviewWindow, _excluded: bool) {}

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
        #[cfg(target_os = "windows")]
        let (ox, oy, ow, oh) = {
            let center_x = position.x + ((old_dimensions.0 * scale) * 0.5).round() as i32;
            let center_y = position.y + ((old_dimensions.1 * scale) * 0.5).round() as i32;
            work_area_near(center_x, center_y)
        };
        #[cfg(not(target_os = "windows"))]
        let (ox, oy, ow, oh) = win
            .current_monitor()
            .ok()
            .flatten()
            .map(|monitor| {
                let work_area = monitor.work_area();
                (
                    work_area.position.x,
                    work_area.position.y,
                    work_area.size.width,
                    work_area.size.height,
                )
            })
            .unwrap_or_else(work_area);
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
/// (u64 LE), then RGBA pixels for browser `ImageData`. Native capture and
/// effects remain BGRA; conversion at this boundary prevents red/blue channel
/// swapping without complicating the hot native pipeline. An empty response
/// means no newer frame. This
/// avoids JSON, base64 expansion, and duplicate-frame transfers.
fn extend_rgba_from_bgra(output: &mut Vec<u8>, bgra: &[u8]) {
    debug_assert_eq!(bgra.len() % 4, 0);
    for pixel in bgra.chunks_exact(4) {
        output.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
}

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
            extend_rgba_from_bgra(&mut payload, &frame.data);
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
                paused: handle.is_paused(),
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
            paused: false,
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
        .plugin(tauri_plugin_notification::init())
        .manage(AppState::default())
        .setup(|app| {
            #[cfg(target_os = "windows")]
            if let Err(err) = register_windows_notification_identity() {
                eprintln!("could not register Kelios notification identity: {err}");
            }
            if let Some(main) = app.get_webview_window("main") {
                set_window_capture_excluded(&main, true);
            }
            if let Some(bubble) = app.get_webview_window("cam-bubble") {
                // Idle bubble includes UI controls; recording startup lifts
                // this only after the camera-only layout is painted.
                set_window_capture_excluded(&bubble, true);
            }
            for label in ["countdown-overlay", "recording-controls"] {
                if let Some(window) = app.get_webview_window(label) {
                    configure_floating_window(&window);
                    set_window_capture_excluded(&window, true);
                }
            }
            if let Some(bubble) = app.get_webview_window("cam-bubble") {
                configure_floating_window(&bubble);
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
            pause_recording,
            resume_recording,
            start_recording_controls_drag,
            show_countdown_overlay,
            hide_countdown_overlay,
            skip_countdown,
            get_countdown_state,
            take_completed_recording,
            get_status,
            get_platform,
            list_audio_devices,
            list_capture_targets,
            get_capture_target_preview,
            list_cameras,
            configure_mic_meter,
            get_mic_level,
            start_camera_preview,
            stop_camera_preview,
            set_camera_background,
            choose_camera_background,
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
