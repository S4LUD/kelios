//! kelios-engine — recording pipeline orchestration.
//!
//! Three stages on dedicated threads joined by bounded channels with a
//! drop-oldest policy on backpressure (plan §3.2):
//!
//! ```text
//! [Capture] → [Focus transform (wgpu)] → [Encoder (ffmpeg)] → MKV → remux MP4
//! ```
//!
//! Zoom hotkeys and the 250 Hz cursor poll feed the transform's crop-rect
//! computation through [`kelios_focus`].

pub mod transform;

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use kelios_capture::{CaptureConfig, CursorSample};
use kelios_encode::{EncodeConfig, EncodedFrame};
use kelios_focus::{Curve, FollowParams, ZoomState, advance_follow, crop_rect, cursor_output_pos};
use kelios_project::{
    AnnotationScene, DEFAULT_WAVEFORM_POINTS_PER_SECOND, ProjectManifest, TrackKind, VisualMask,
    summarize_float_wav,
};
use tracing::info;

/// Audio device listing/selection (surfaced for the settings UI).
pub use kelios_audio::{AudioDevice, VoiceProcessing, NoiseSuppression, list_devices};
/// Camera device listing (surfaced for the settings UI).
pub use kelios_cam::{CameraDevice, list_cameras};
/// Native screen/window target discovery and validation for the shell.
pub use kelios_capture::{
    CaptureSource, CaptureSourceKind, CaptureTarget, capture_source_thumbnail,
    list_capture_sources, resolve_capture_target, resolve_region_target,
};
pub use kelios_encode::OutputFormat;
/// PiP corner type (surfaced for the settings UI).
pub use kelios_focus::PipCorner;

/// Persistent microphone-meter API surfaced for the Tauri shell.
pub use kelios_audio::{MicMeterHandle, SharedLevel, load_level as load_audio_level, shared_level};

pub fn spawn_mic_meter(device: Option<String>) -> Result<MicMeterHandle> {
    kelios_audio::spawn_mic_meter(device)
}

pub fn spawn_system_meter(device: Option<String>) -> Result<MicMeterHandle> {
    kelios_audio::spawn_system_meter(device)
}

/// Webcam PiP configuration.
#[derive(Debug, Clone)]
pub struct CameraConfig {
    /// Explicit camera endpoint ID (`None` = first available camera).
    pub device_id: Option<String>,
    /// PiP tile width in output px (height follows camera aspect).
    pub pip_width: u32,
    /// PiP placement (`Auto` avoids the zoom focus).
    pub position: kelios_focus::PipCorner,
    /// Mirror horizontally (front-camera feel).
    pub mirror: bool,
    /// Force decoder-assisted modes (diagnostics override).
    pub prefer_encoded: bool,
}

/// Existing camera output owned by the shell. Window and region capture use
/// this to composite the visible preview without opening the device twice.
#[derive(Debug, Clone)]
pub struct ExternalCameraConfig {
    pub slot: kelios_cam::CamSlot,
    pub pip_width: u32,
    pub placement: CameraPlacement,
    pub shape: CameraShape,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CameraShape {
    #[default]
    Circle,
    Rectangle,
    Portrait,
}

#[derive(Debug, Clone, Copy)]
pub enum CameraPlacement {
    Corner(kelios_focus::PipCorner),
    Absolute { x: i32, y: i32 },
}

/// A live camera feed for the transform thread.
#[derive(Clone)]
struct CamFeed {
    slot: kelios_cam::CamSlot,
    placement: CameraPlacement,
    pip_width: Option<u32>,
    shape: CameraShape,
}

type SharedCamFeed = Arc<Mutex<Option<CamFeed>>>;

/// Where zoom-toggle events come from.
#[derive(Debug, Clone, Default)]
pub enum ToggleSource {
    /// No zoom toggles (rare; useful for baseline tests).
    #[default]
    None,
    /// Register the global hotkey combos (live usage).
    Hotkeys,
    /// Fire preset toggles on a fixed schedule — ms-since-start → preset
    /// index. Used by the spike binary so acceptance runs need no keypresses.
    Demo(Vec<(u64, usize)>),
}

/// Engine configuration (M0: hardcoded values, TOML config arrives in M1).
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub fps: u32,
    pub capture_target: CaptureTarget,
    pub out_dir: PathBuf,
    pub recording_name: String,
    /// Container the user wants on disk (MP4 via crash-safe remux, or MKV).
    pub format: OutputFormat,
    /// Export synchronized screen, camera, microphone, and system-audio files
    /// into a project folder instead of baking everything into one video.
    pub separate_media: bool,
    /// Publish a throttled, downscaled copy for the floating live monitor.
    pub live_preview: bool,
    pub cursor_size_percent: u16,
    /// Preserve pointer activity and generate a non-destructive zoom plan.
    pub auto_zoom: kelios_project::AutoZoomSettings,
    pub transition_ms: f32,
    pub follow_smoothing: f32,
    pub dead_zone_px: f32,
    /// Capture microphone audio (mixed with system audio when both on).
    pub audio_mic: bool,
    /// Capture desktop (loopback) audio.
    pub audio_system: bool,
    /// System-audio input gain, where 1.0 is unity.
    pub audio_system_gain: f32,
    /// Microphone input gain, where 1.0 is unity.
    pub audio_mic_gain: f32,
    /// Explicit mic endpoint ID (`None` = Windows default).
    pub audio_mic_device: Option<String>,
    /// Explicit system endpoint ID (`None` = Windows default).
    pub audio_system_device: Option<String>,
    /// Microphone-only cleanup; system audio always bypasses this chain.
    pub voice_processing: VoiceProcessing,
    pub noise_suppression: NoiseSuppression,
    /// Webcam PiP (`None` = off).
    pub camera: Option<CameraConfig>,
    /// Reuse a camera preview already running in the shell.
    pub external_camera: Option<ExternalCameraConfig>,
    pub toggles: ToggleSource,
}

/// Recommended recording fps for this device (the "use the device fps" mode):
/// matches the display's refresh rate exactly (75 Hz → 75 fps, 144 Hz →
/// 144 fps) without an artificial upper cap or software-encoder downgrade.
/// Actual capture throughput remains dependent on the device and encoder.
pub fn recommended_fps() -> u32 {
    kelios_capture::primary_refresh_hz()
        .unwrap_or(30)
        .max(1)
}

/// Summary of either a combined recording or a separate-media project.
#[derive(Debug, Clone)]
pub struct RecordingOutput {
    pub output_path: PathBuf,
    pub format: OutputFormat,
    pub frames_written: u64,
    pub backend: kelios_encode::Backend,
    pub fps: u32,
    pub duration_s: f64,
    pub has_audio: bool,
    pub separate_media: bool,
    pub track_count: usize,
    pub audio_processing_warning: Option<String>,
    pub project: ProjectManifest,
}

pub fn recommended_fps_for_target(target: &CaptureTarget) -> u32 {
    kelios_capture::target_refresh_hz(target)
        .or_else(kelios_capture::primary_refresh_hz)
        .unwrap_or(30)
        .max(1)
}

/// Shared pipeline counters.
#[derive(Clone)]
pub struct EngineStats {
    pub frames_captured: Arc<AtomicU64>,
    pub frames_encoded: Arc<AtomicU64>,
    pub frames_dropped_capture: Arc<AtomicU64>,
    pub frames_dropped_transform: Arc<AtomicU64>,
    /// Frames re-emitted because the screen was static (WGC is
    /// change-driven; the output must stay constant-fps).
    pub frames_duplicated: Arc<AtomicU64>,
}

/// Latest composited recording frame for the capture-excluded monitor window.
/// Pixels are RGBA so the WebView can upload them directly to a canvas.
#[derive(Clone)]
pub struct RecordingPreviewFrame {
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub sequence: u64,
    pub bgra: bool,
}

pub type RecordingPreviewSlot = Arc<Mutex<Option<RecordingPreviewFrame>>>;

/// Live zoom status for UI / status reporting.
#[derive(Clone)]
pub struct ZoomStatus {
    pub active: Arc<AtomicBool>,
    pub scale: Arc<Mutex<f32>>,
    pub preset_id: Arc<Mutex<String>>,
}

mod annotations;
mod audio_pipeline;
mod camera_composition;
mod camera_timeline;
mod control;
mod recording_loop;
mod runtime_camera;
mod session;

use annotations::*;
use audio_pipeline::*;
use camera_composition::external_camera_feed;
pub use control::EngineHandle;
use control::{MediaClock, ToggleControl};
use recording_loop::*;
use session::add_manifest_track;
pub use session::start;
