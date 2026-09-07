//! Kelios — Tauri shell (kz-app equivalent): hosts the Dioxus UI and drives
//! the recording engine via IPC commands. The UI process never touches video
//! frames — it only starts/stops the engine and reads stats (plan §3.1).

use std::sync::Mutex;

use kelios_engine::{start, EngineConfig, EngineHandle, OutputFormat, ToggleSource};
use serde::Serialize;
use tauri::{Manager, State};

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
        Self { ok: true, data: Some(data), error: None }
    }
    fn err(error: impl Into<String>) -> Self {
        Self { ok: false, data: None, error: Some(error.into()) }
    }
}

#[derive(Default)]
struct AppState(Mutex<Option<EngineHandle>>);

#[derive(Serialize, Clone)]
struct StartInfo {
    width: u32,
    height: u32,
    out_dir: String,
    recording_name: String,
}

#[derive(Serialize, Clone)]
struct DoneInfo {
    output_path: String,
    format: String,
    frames_written: u64,
    backend: String,
    fps: u32,
    duration_s: f64,
}

#[derive(Serialize, Clone)]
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
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<StartInfo> {
    let mut guard = state.0.lock().unwrap();
    if guard.is_some() {
        return OpResult::err("already recording");
    }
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
        follow_smoothing: 0.35,
        dead_zone_px: 20.0,
        toggles: ToggleSource::Hotkeys,
    };
    match start(config) {
        Ok(handle) => {
            *guard = Some(handle);
            // Exact monitor size is not yet exposed by the engine handle;
            // the spike binary is the M0 acceptance vehicle for sizing.
            OpResult::ok(StartInfo {
                width: 0,
                height: 0,
                out_dir: out_dir.to_string_lossy().into_owned(),
                recording_name,
            })
        }
        Err(err) => OpResult::err(format!("failed to start recording: {err:#}")),
    }
}

#[tauri::command]
fn stop_recording(state: State<AppState>) -> OpResult<DoneInfo> {
    let handle = state.0.lock().unwrap().take();
    match handle {
        Some(handle) => match handle.stop() {
            Ok(output) => OpResult::ok(DoneInfo {
                output_path: output.output_path.to_string_lossy().into_owned(),
                format: output.format.to_string(),
                frames_written: output.frames_written,
                backend: output.backend.to_string(),
                fps: output.fps,
                duration_s: output.duration_s,
            }),
            Err(err) => OpResult::err(format!("recording failed: {err:#}")),
        },
        None => OpResult::err("not recording"),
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
                elapsed_ms: handle.elapsed_ms(),
                frames_captured: handle.stats.frames_captured.load(Ordering::Relaxed),
                frames_encoded: handle.stats.frames_encoded.load(Ordering::Relaxed),
                frames_dropped: handle.stats.frames_dropped_capture.load(Ordering::Relaxed)
                    + handle.stats.frames_dropped_transform.load(Ordering::Relaxed),
                zoom_active: handle.zoom.active.load(Ordering::Relaxed),
                zoom_scale: *handle.zoom.scale.lock().unwrap(),
                zoom_preset: handle.zoom.preset_id.lock().unwrap().clone(),
            }
        }
        None => StatusInfo {
            recording: false,
            elapsed_ms: 0,
            frames_captured: 0,
            frames_encoded: 0,
            frames_dropped: 0,
            zoom_active: false,
            zoom_scale: 1.0,
            zoom_preset: String::from("-"),
        },
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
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
            }
        })
        .invoke_handler(tauri::generate_handler![
            start_recording,
            stop_recording,
            get_status
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
