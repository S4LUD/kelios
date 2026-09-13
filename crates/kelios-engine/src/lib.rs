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
    DEFAULT_WAVEFORM_POINTS_PER_SECOND, ProjectManifest, TrackKind, summarize_float_wav,
};
use tracing::info;

/// Audio device listing/selection (surfaced for the settings UI).
pub use kelios_audio::{AudioDevice, VoiceProcessing, list_devices};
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
    pub circle: bool,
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
    circle: bool,
}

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
    /// Webcam PiP (`None` = off).
    pub camera: Option<CameraConfig>,
    /// Reuse a camera preview already running in the shell.
    pub external_camera: Option<ExternalCameraConfig>,
    pub toggles: ToggleSource,
}

/// Recommended recording fps for this device (the "use the device fps" mode):
/// matches the display's refresh rate exactly (75 Hz → 75 fps, 144 Hz →
/// 144 fps) with no cap. On the software-encode fallback it is capped to
/// 30 so weak machines stay within the performance budget (plan §3.2
/// rule 2, §4).
pub fn recommended_fps() -> u32 {
    kelios_capture::primary_refresh_hz()
        .unwrap_or(30)
        .clamp(1, 240)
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
    pub project: ProjectManifest,
}

pub fn recommended_fps_for_target(target: &CaptureTarget) -> u32 {
    kelios_capture::target_refresh_hz(target)
        .or_else(kelios_capture::primary_refresh_hz)
        .unwrap_or(30)
        .clamp(1, 240)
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
}

pub type RecordingPreviewSlot = Arc<Mutex<Option<RecordingPreviewFrame>>>;

/// Live zoom status for UI / status reporting.
#[derive(Clone)]
pub struct ZoomStatus {
    pub active: Arc<AtomicBool>,
    pub scale: Arc<Mutex<f32>>,
    pub preset_id: Arc<Mutex<String>>,
}

#[derive(Clone)]
struct MediaClock {
    epoch: Instant,
    state: Arc<Mutex<MediaClockState>>,
}

struct MediaClockState {
    paused_at: Option<Instant>,
    paused_total: Duration,
}

impl MediaClock {
    fn new(epoch: Instant) -> Self {
        Self {
            epoch,
            state: Arc::new(Mutex::new(MediaClockState {
                paused_at: None,
                paused_total: Duration::ZERO,
            })),
        }
    }

    fn elapsed(&self) -> Duration {
        let state = self.state.lock().unwrap();
        let end = state.paused_at.unwrap_or_else(Instant::now);
        end.saturating_duration_since(self.epoch)
            .saturating_sub(state.paused_total)
    }

    fn pause(&self) {
        let mut state = self.state.lock().unwrap();
        if state.paused_at.is_none() {
            state.paused_at = Some(Instant::now());
        }
    }

    fn resume(&self) {
        let mut state = self.state.lock().unwrap();
        if let Some(paused_at) = state.paused_at.take() {
            state.paused_total += paused_at.elapsed();
        }
    }
}

/// Control for the toggle source (hotkeys or demo schedule).
enum ToggleControl {
    Hotkeys(kelios_hotkeys::HotkeyHandle),
    Demo {
        join: JoinHandle<()>,
        stop: Arc<AtomicBool>,
    },
}

impl ToggleControl {
    fn stop(self) {
        match self {
            ToggleControl::Hotkeys(handle) => handle.stop(),
            ToggleControl::Demo { join, stop } => {
                stop.store(true, Ordering::Relaxed);
                let _ = join.join();
            }
        }
    }
}

/// Handle to a running recording pipeline.
pub struct EngineHandle {
    pub stats: EngineStats,
    pub zoom: ZoomStatus,
    /// Live level from the recorder's existing microphone stream.
    pub mic_level: SharedLevel,
    /// Live level from the recorder's existing system-audio stream.
    pub system_level: SharedLevel,
    /// Effective output rate after encoder capability fallback.
    pub fps: u32,
    /// Downscaled, throttled copy of the exact frame sent to the encoder.
    pub preview: RecordingPreviewSlot,
    pub epoch: Instant,
    clock: MediaClock,
    paused: Arc<AtomicBool>,
    capture: Option<kelios_capture::CaptureHandle>,
    encoder: Option<kelios_encode::EncoderHandle>,
    pipeline_failure: Arc<Mutex<Option<String>>>,
    camera_track: Option<JoinHandle<Result<Option<kelios_encode::RecordingOutput>>>>,
    separate_media: bool,
    project_dir: Option<PathBuf>,
    audio_tracks: Vec<(TrackKind, PathBuf)>,
    toggles: Option<ToggleControl>,
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn elapsed_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    /// Frames encoded so far.
    pub fn frames_encoded(&self) -> u64 {
        self.stats.frames_encoded.load(Ordering::Relaxed)
    }

    pub fn failure(&self) -> Option<String> {
        self.encoder
            .as_ref()
            .and_then(|encoder| encoder.failure())
            .or_else(|| self.pipeline_failure.lock().unwrap().clone())
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Acquire)
    }

    pub fn pause(&mut self) {
        if !self.paused.swap(true, Ordering::AcqRel) {
            self.clock.pause();
        }
    }

    pub fn resume(&mut self) {
        if self.paused.load(Ordering::Acquire) {
            self.clock.resume();
            self.paused.store(false, Ordering::Release);
        }
    }

    /// Stops the pipeline and finalizes the recording (MKV → MP4 remux).
    ///
    /// Order matters: signal stop → capture threads exit and drop the frame
    /// channel → transform drains and drops the encode channel → encoder
    /// finalizes the MKV and remuxes.
    pub fn stop(mut self) -> Result<RecordingOutput> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(toggles) = self.toggles.take() {
            toggles.stop();
        }
        let capture_error = self.capture.take().and_then(|capture| capture.stop().err());
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
        let pipeline_error = self
            .pipeline_failure
            .lock()
            .unwrap()
            .take()
            .map(anyhow::Error::msg);
        let encoder = self.encoder.take().context("encoder already finalized")?;
        let screen = encoder
            .finalize()
            .map_err(|encoder_error| capture_error.or(pipeline_error).unwrap_or(encoder_error))?;
        if !self.separate_media {
            let project_root = screen
                .output_path
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."));
            let project_id = screen
                .output_path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("kelios-recording");
            let mut project = ProjectManifest::new(project_id, screen.duration_s, screen.fps);
            add_manifest_track(
                &mut project,
                TrackKind::Screen,
                &screen.output_path,
                project_root,
            )?;
            if screen.has_audio {
                let waveform = match kelios_encode::summarize_media_audio(&screen.output_path) {
                    Ok(waveform) => waveform,
                    Err(error) => {
                        tracing::warn!("could not generate combined audio waveform: {error:#}");
                        None
                    }
                };
                let relative =
                    screen
                        .output_path
                        .strip_prefix(project_root)
                        .with_context(|| {
                            format!(
                                "recording {} is outside its media directory {}",
                                screen.output_path.display(),
                                project_root.display()
                            )
                        })?;
                project.add_embedded_audio_track(
                    relative.to_string_lossy().replace('\\', "/"),
                    waveform,
                );
            }
            project.validate().context("generated project is invalid")?;
            return Ok(RecordingOutput {
                output_path: screen.output_path,
                format: screen.format,
                frames_written: screen.frames_written,
                backend: screen.backend,
                fps: screen.fps,
                duration_s: screen.duration_s,
                has_audio: screen.has_audio,
                separate_media: false,
                track_count: project.tracks.len(),
                project,
            });
        }

        let project_dir = self
            .project_dir
            .context("separate-media project directory missing")?;
        let project_id = project_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("kelios-project");
        let mut manifest = ProjectManifest::new(project_id, screen.duration_s, screen.fps);
        add_manifest_track(
            &mut manifest,
            TrackKind::Screen,
            &screen.output_path,
            &project_dir,
        )?;
        if let Some(camera) = self.camera_track.take() {
            match camera.join() {
                Ok(Ok(Some(output))) => {
                    add_manifest_track(
                        &mut manifest,
                        TrackKind::Camera,
                        &output.output_path,
                        &project_dir,
                    )?;
                }
                Ok(Ok(None)) => info!("camera track omitted because no camera frame arrived"),
                Ok(Err(err)) => tracing::warn!("camera track could not be finalized: {err:#}"),
                Err(_) => tracing::warn!("camera track thread panicked"),
            }
        }
        for &(kind, ref path) in &self.audio_tracks {
            if path
                .metadata()
                .map(|metadata| metadata.len() > 44)
                .unwrap_or(false)
            {
                add_manifest_track(&mut manifest, kind, path, &project_dir)?;
            }
        }
        manifest
            .validate()
            .context("generated project is invalid")?;
        let manifest_path = project_dir.join("project.json");
        let temporary = project_dir.join(format!("project.json.{}.tmp", std::process::id()));
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        let mut manifest_file = std::fs::File::create(&temporary)
            .with_context(|| format!("create {}", temporary.display()))?;
        std::io::Write::write_all(&mut manifest_file, &manifest_bytes)?;
        manifest_file.sync_all()?;
        drop(manifest_file);
        std::fs::rename(&temporary, &manifest_path)?;
        Ok(RecordingOutput {
            output_path: project_dir,
            format: screen.format,
            frames_written: screen.frames_written,
            backend: screen.backend,
            fps: screen.fps,
            duration_s: screen.duration_s,
            has_audio: self.audio_tracks.iter().any(|(_, path)| path.exists()),
            separate_media: true,
            track_count: manifest.tracks.len(),
            project: manifest,
        })
    }
}

fn add_manifest_track(
    manifest: &mut ProjectManifest,
    kind: TrackKind,
    path: &std::path::Path,
    root: &std::path::Path,
) -> Result<()> {
    let relative = path.strip_prefix(root).with_context(|| {
        format!(
            "track asset {} is outside project directory {}",
            path.display(),
            root.display()
        )
    })?;
    manifest.add_recording_track(kind, relative.to_string_lossy().replace('\\', "/"));
    if matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio) {
        match std::fs::File::open(path).and_then(|file| {
            let mut reader = std::io::BufReader::new(file);
            summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND)
                .map_err(std::io::Error::other)
        }) {
            Ok(waveform) => manifest.set_track_waveform(kind, waveform),
            Err(error) => tracing::warn!(
                "could not generate {} waveform for {}: {error}",
                kind.display_name(),
                path.display()
            ),
        }
    }
    Ok(())
}

/// Starts a recording pipeline for the selected display, window, or region.
///
/// Returns once capture is live (WGC initialized) — the transform and
/// encoder keep running on their own threads.
pub fn start(config: EngineConfig) -> Result<EngineHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let recording_out_dir = if config.separate_media {
        config.out_dir.join(&config.recording_name)
    } else {
        config.out_dir.clone()
    };
    std::fs::create_dir_all(&recording_out_dir)
        .with_context(|| format!("create_dir_all {}", recording_out_dir.display()))?;

    // Software-encode fallback caps to 30 fps (plan §3.2 rule 2); hardware
    // encoders take the requested fps as-is. Probing also warms the cached
    // backend detection the encoder thread would do anyway.
    let backend = kelios_encode::preflight(&recording_out_dir)?;
    let requested_fps = config.fps.clamp(1, 240);
    let fps = if backend == kelios_encode::Backend::X264 {
        requested_fps.min(30)
    } else {
        requested_fps
    };
    if requested_fps != config.fps {
        info!(
            "recording frame rate clamped from {} to {requested_fps} fps",
            config.fps
        );
    }
    if fps != requested_fps {
        info!(
            "software encoder fallback: capping recording from {} to {fps} fps",
            requested_fps
        );
    }

    // Preflight may launch FFmpeg probes and must not count toward the media
    // timeline. Both video and audio use this epoch as their common clock.
    let epoch = Instant::now();
    let clock = MediaClock::new(epoch);

    // Capture → transform channel (bounded: backpressure drops oldest).
    let (frame_tx, frame_rx) = bounded::<kelios_capture::CapturedFrame>(4);
    let capture = kelios_capture::spawn_capture(
        &CaptureConfig {
            fps,
            target: config.capture_target,
        },
        epoch,
        frame_tx,
        frame_rx.clone(),
        stop.clone(),
    )?;
    let source = capture.source_size;
    info!(
        "engine: capture live at {}x{} @{}fps",
        source.0, source.1, fps
    );

    // Transform → encode channel.
    // Encoding is timeline-critical: unlike source capture, transformed
    // output frames must never be evicted or the saved video runs fast.
    let (enc_tx, enc_rx) = bounded::<EncodedFrame>(2);

    // Zoom state shared between the control thread (writes) and the
    // transform (reads per frame).
    let zoom_state = Arc::new(Mutex::new(ZoomState::new(
        kelios_hotkeys::M0_PRESETS[0].scale,
        config.transition_ms,
        Curve::Cubic,
    )));
    let zoom_status = ZoomStatus {
        active: Arc::new(AtomicBool::new(false)),
        scale: Arc::new(Mutex::new(1.0)),
        preset_id: Arc::new(Mutex::new(String::from("-"))),
    };
    let recording_preview: RecordingPreviewSlot = Arc::new(Mutex::new(None));

    // Toggle source: global hotkeys or a scripted demo schedule.
    let (toggle_tx, toggle_rx) = bounded::<kelios_hotkeys::HotkeyEvent>(16);
    let toggles = match config.toggles {
        ToggleSource::None => None,
        ToggleSource::Hotkeys => match kelios_hotkeys::spawn_hotkey_thread(toggle_tx, stop.clone())
        {
            Ok(handle) => Some(ToggleControl::Hotkeys(handle)),
            Err(err) => {
                // Don't leak the already-live capture thread.
                let _ = capture.stop();
                return Err(err.context("failed to register global hotkeys"));
            }
        },
        ToggleSource::Demo(schedule) => {
            let join = spawn_demo_thread(schedule, epoch, toggle_tx, stop.clone())?;
            Some(ToggleControl::Demo {
                join,
                stop: stop.clone(),
            })
        }
    };

    // Control thread: preset toggles → zoom state.
    let control_stop = stop.clone();
    let control_zoom = zoom_state.clone();
    let control_status = zoom_status.clone();
    let control_clock = clock.clone();
    let control_join = std::thread::Builder::new()
        .name("kelios-zoom-ctl".into())
        .spawn(move || {
            let mut manual_on = false;
            while !control_stop.load(Ordering::Relaxed) {
                match toggle_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => {
                        let preset = &kelios_hotkeys::M0_PRESETS[event.preset_index];
                        let now = control_clock.elapsed().as_millis() as u64;
                        let mut zoom = control_zoom.lock().unwrap();
                        // Pressing the active preset's combo zooms out;
                        // pressing a different preset retargets to it.
                        let target = if manual_on && zoom.target_scale() == preset.scale {
                            1.0
                        } else {
                            preset.scale
                        };
                        manual_on = target > 1.0;
                        zoom.set_target(target, now as f64);
                        control_status.active.store(manual_on, Ordering::Relaxed);
                        *control_status.preset_id.lock().unwrap() = if manual_on {
                            preset.id.to_string()
                        } else {
                            String::from("-")
                        };
                        info!(
                            "zoom toggle: preset={} scale={:.2} on={} (t={now}ms)",
                            preset.id, preset.scale, manual_on
                        );
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })?;

    // Transform thread. Encoder spawned first so the channel's consumer
    // exists before the transform starts producing.
    let engine_stats = EngineStats {
        frames_captured: capture.stats.frames_captured.clone(),
        frames_encoded: Arc::new(AtomicU64::new(0)),
        frames_dropped_capture: capture.stats.frames_dropped.clone(),
        frames_dropped_transform: Arc::new(AtomicU64::new(0)),
        frames_duplicated: Arc::new(AtomicU64::new(0)),
    };
    // Audio pipeline. Capture threads feed the mixer; a wall-clock-paced
    // writer drains mixed 48 kHz mono into a raw f32le stereo sidecar. Missing
    // device packets become silence, keeping audio locked to the video clock.
    let mut extra_joins: Vec<JoinHandle<()>> = Vec::new();
    let mic_level = kelios_audio::shared_level();
    let system_level = kelios_audio::shared_level();
    let mut audio_tracks = Vec::new();
    let audio_pcm: Option<PathBuf> = if config.audio_mic || config.audio_system {
        let mut audio_mixer = kelios_audio::Mixer::new(config.audio_system, config.audio_mic);
        audio_mixer.set_input_gains(config.audio_system_gain, config.audio_mic_gain);
        let mixer = Arc::new(Mutex::new(audio_mixer));
        extra_joins.extend(kelios_audio::spawn_audio_capture(
            kelios_audio::AudioSources {
                system: config.audio_system,
                mic: config.audio_mic,
                system_device: config.audio_system_device.clone(),
                mic_device: config.audio_mic_device.clone(),
                voice_processing: config.voice_processing,
            },
            mixer.clone(),
            stop.clone(),
            paused.clone(),
            mic_level.clone(),
            system_level.clone(),
        ));
        if config.separate_media {
            let system_path = recording_out_dir.join("system-audio.wav");
            let mic_path = recording_out_dir.join("microphone.wav");
            if config.audio_system {
                audio_tracks.push((TrackKind::SystemAudio, system_path.clone()));
            }
            if config.audio_mic {
                audio_tracks.push((TrackKind::Microphone, mic_path.clone()));
            }
            let (writer_mixer, writer_stop, writer_clock, writer_paused) =
                (mixer.clone(), stop.clone(), clock.clone(), paused.clone());
            let write_system = config.audio_system;
            let write_mic = config.audio_mic;
            extra_joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-stem-writer".into())
                    .spawn(move || {
                        run_stem_writer(
                            system_path,
                            mic_path,
                            write_system,
                            write_mic,
                            writer_mixer,
                            writer_stop,
                            writer_clock,
                            writer_paused,
                        )
                    })
                    .expect("failed to spawn audio stem writer thread"),
            );
            None
        } else {
            let pcm_path = recording_out_dir.join(format!("{}.pcm", config.recording_name));
            let (writer_mixer, writer_stop, writer_path, writer_clock, writer_paused) = (
                mixer.clone(),
                stop.clone(),
                pcm_path.clone(),
                clock.clone(),
                paused.clone(),
            );
            extra_joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-writer".into())
                    .spawn(move || {
                        run_audio_writer(
                            writer_path,
                            writer_mixer,
                            writer_stop,
                            writer_clock,
                            writer_paused,
                        )
                    })
                    .expect("failed to spawn audio writer thread"),
            );
            Some(pcm_path)
        }
    } else {
        None
    };

    // Webcam PiP. The capture thread keeps only the newest pre-scaled
    // frame in the slot; a missing/busy camera logs and records without
    // PiP instead of failing.
    let cam_feed: Option<CamFeed> = config
        .external_camera
        .as_ref()
        .map(|cfg| CamFeed {
            slot: cfg.slot.clone(),
            placement: cfg.placement,
            pip_width: Some(cfg.pip_width),
            circle: cfg.circle,
        })
        .or_else(|| {
            config.camera.as_ref().and_then(|cfg| {
                let slot: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
                let join = kelios_cam::spawn_camera_capture(
                    kelios_cam::CamRequest {
                        device_id: cfg.device_id.clone(),
                        target_width: cfg.pip_width,
                        target_height: (cfg.pip_width * 9 / 16).max(36),
                        mirror: cfg.mirror,
                        prefer_encoded: cfg.prefer_encoded,
                    },
                    slot.clone(),
                    stop.clone(),
                )?;
                extra_joins.push(join);
                Some(CamFeed {
                    slot,
                    placement: CameraPlacement::Corner(cfg.position),
                    pip_width: None,
                    circle: false,
                })
            })
        });

    let camera_track = if config.separate_media {
        cam_feed.as_ref().and_then(|feed| {
            match spawn_camera_track(
                feed.slot.clone(),
                recording_out_dir.clone(),
                config.format,
                fps,
                clock.clone(),
                stop.clone(),
                paused.clone(),
            ) {
                Ok(handle) => Some(handle),
                Err(err) => {
                    tracing::warn!("camera track unavailable: {err:#}");
                    None
                }
            }
        })
    } else {
        None
    };

    let encoder = kelios_encode::spawn_encoder(
        EncodeConfig {
            width: source.0,
            height: source.1,
            fps,
            out_dir: recording_out_dir.clone(),
            recording_name: if config.separate_media {
                String::from("screen")
            } else {
                config.recording_name.clone()
            },
            format: config.format,
            audio_pcm: audio_pcm.clone(),
        },
        enc_rx,
    );

    let transform_stats = engine_stats.clone();
    let transform_zoom = zoom_state.clone();
    let transform_status_scale = zoom_status.scale.clone();
    let transform_cursor = capture.cursor.clone();
    let transform_clicks = capture.clicks.clone();
    let transform_cam = if config.separate_media {
        None
    } else {
        cam_feed.clone()
    };
    let transform_stop = stop.clone();
    let transform_clock = clock.clone();
    let transform_paused = paused.clone();
    let pipeline_failure = Arc::new(Mutex::new(None));
    let transform_failure = pipeline_failure.clone();
    let transform_preview = recording_preview.clone();
    let transform_follow = FollowParams {
        smoothing: config.follow_smoothing,
        dead_zone_px: config.dead_zone_px,
    };
    let transform_join = std::thread::Builder::new()
        .name("kelios-transform".into())
        .spawn(move || {
            let result = run_transform(
                transform_clock,
                frame_rx,
                enc_tx,
                transform_stop,
                transform_paused,
                transform_stats,
                transform_zoom,
                transform_status_scale,
                transform_cursor,
                transform_clicks,
                transform_cam,
                transform_follow,
                source,
                fps,
                transform_preview,
            );
            // Transform failures are logged; the encoder still gets a clean
            // channel close so the recording finalizes with what was made.
            if let Err(err) = result {
                let message = format!("transform thread failed: {err:#}");
                *transform_failure.lock().unwrap() = Some(message.clone());
                tracing::error!("{message}");
            }
        })?;

    let mut joins = vec![control_join, transform_join];
    joins.extend(extra_joins);
    Ok(EngineHandle {
        stats: engine_stats,
        zoom: zoom_status,
        mic_level,
        system_level,
        fps,
        preview: recording_preview,
        epoch,
        clock,
        paused,
        capture: Some(capture),
        encoder: Some(encoder),
        pipeline_failure,
        camera_track,
        separate_media: config.separate_media,
        project_dir: config.separate_media.then_some(recording_out_dir),
        audio_tracks,
        toggles,
        stop,
        joins,
    })
}

/// Drains mixed audio into a raw f32le stereo sidecar until `stop`, then
/// flushes leftovers so the mux sees the full take.
fn run_audio_writer(
    path: PathBuf,
    mixer: Arc<Mutex<kelios_audio::Mixer>>,
    stop: Arc<AtomicBool>,
    clock: MediaClock,
    paused: Arc<AtomicBool>,
) {
    use std::io::Write;
    let mut file = match std::fs::File::create(&path) {
        Ok(f) => f,
        Err(err) => {
            info!("audio sidecar unavailable ({err}), recording video-only");
            return;
        }
    };
    const BLOCK_FRAMES: usize = 960; // 20 ms at 48 kHz
    const BLOCK_NANOS: u128 = 20_000_000;
    let mut blocks_written: u128 = 0;
    let mut frames_total: u64 = 0;
    loop {
        if paused.load(Ordering::Acquire) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            mixer.lock().unwrap().clear_queued();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let blocks_due = clock.elapsed().as_nanos() / BLOCK_NANOS;
        while blocks_written < blocks_due {
            let mono = mixer
                .lock()
                .unwrap()
                .pop_mixed(BLOCK_FRAMES)
                .unwrap_or_else(|| vec![[0.0; 2]; BLOCK_FRAMES]);
            let mut bytes = Vec::with_capacity(mono.len() * 8);
            for [left, right] in &mono {
                bytes.extend_from_slice(&left.to_le_bytes());
                bytes.extend_from_slice(&right.to_le_bytes());
            }
            if let Err(err) = file.write_all(&bytes) {
                info!("audio sidecar write failed ({err}), recording video-only");
                return;
            }
            frames_total += mono.len() as u64;
            blocks_written += 1;
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let next_nanos = (blocks_written + 1) * BLOCK_NANOS;
        let remaining = next_nanos.saturating_sub(clock.elapsed().as_nanos());
        std::thread::sleep(Duration::from_nanos(remaining.min(BLOCK_NANOS) as u64));
    }
    let received = mixer.lock().unwrap().received();
    if received.0 == 0 && received.1 == 0 {
        drop(file);
        let _ = std::fs::remove_file(&path);
        info!("audio devices produced no samples; recording finalized video-only");
        return;
    }
    info!(
        "audio sidecar: {:.1}s mixed ({} system + {} mic frames, {})",
        frames_total as f64 / kelios_audio::MIX_RATE as f64,
        received.0,
        received.1,
        path.display()
    );
}

fn spawn_camera_track(
    slot: kelios_cam::CamSlot,
    out_dir: PathBuf,
    format: OutputFormat,
    fps: u32,
    clock: MediaClock,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
) -> Result<JoinHandle<Result<Option<kelios_encode::RecordingOutput>>>> {
    std::thread::Builder::new()
        .name("kelios-camera-track".into())
        .spawn(move || {
            let first = loop {
                if let Some(frame) = slot.lock().unwrap().clone() {
                    break frame;
                }
                if stop.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let width = first.width & !1;
            let height = first.height & !1;
            if width == 0 || height == 0 {
                return Ok(None);
            }
            let (tx, rx) = bounded::<EncodedFrame>(2);
            let encoder = kelios_encode::spawn_encoder(
                EncodeConfig {
                    width,
                    height,
                    fps,
                    out_dir,
                    recording_name: String::from("camera"),
                    format,
                    audio_pcm: None,
                },
                rx,
            );
            let mut latest = first;
            let mut frames_sent = 0u64;
            loop {
                if let Some(frame) = slot.lock().unwrap().clone() {
                    latest = frame;
                }
                if paused.load(Ordering::Acquire) {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let due = frame_count_for_duration(clock.elapsed(), fps);
                while frames_sent < due {
                    let frame = if latest.width == width && latest.height == height {
                        Some(latest.clone())
                    } else {
                        kelios_cam::resize_bgra_frame(&latest, width, height)
                    };
                    if let Some(frame) = frame {
                        if tx
                            .send(EncodedFrame {
                                data: frame.data.to_vec(),
                            })
                            .is_err()
                        {
                            return encoder.finalize().map(Some);
                        }
                    }
                    frames_sent += 1;
                }
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(tx);
            encoder.finalize().map(Some)
        })
        .context("failed to spawn camera track thread")
}

#[allow(clippy::too_many_arguments)]
fn run_stem_writer(
    system_path: PathBuf,
    mic_path: PathBuf,
    write_system: bool,
    write_mic: bool,
    mixer: Arc<Mutex<kelios_audio::Mixer>>,
    stop: Arc<AtomicBool>,
    clock: MediaClock,
    paused: Arc<AtomicBool>,
) {
    use std::io::Write;
    let mut system_file = write_system
        .then(|| create_float_wav(&system_path))
        .transpose()
        .ok()
        .flatten();
    let mut mic_file = write_mic
        .then(|| create_float_wav(&mic_path))
        .transpose()
        .ok()
        .flatten();
    const BLOCK_FRAMES: usize = 960;
    const BLOCK_NANOS: u128 = 20_000_000;
    let mut blocks_written = 0u128;
    let mut frames_total = 0u64;
    loop {
        if paused.load(Ordering::Acquire) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            mixer.lock().unwrap().clear_queued();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let blocks_due = clock.elapsed().as_nanos() / BLOCK_NANOS;
        while blocks_written < blocks_due {
            let (system, mic) = mixer
                .lock()
                .unwrap()
                .pop_stems(BLOCK_FRAMES)
                .unwrap_or_else(|| (vec![[0.0; 2]; BLOCK_FRAMES], vec![[0.0; 2]; BLOCK_FRAMES]));
            if let Some(file) = system_file.as_mut() {
                if file.write_all(&stereo_f32_bytes(&system)).is_err() {
                    system_file = None;
                    let _ = std::fs::remove_file(&system_path);
                }
            }
            if let Some(file) = mic_file.as_mut() {
                if file.write_all(&stereo_f32_bytes(&mic)).is_err() {
                    mic_file = None;
                    let _ = std::fs::remove_file(&mic_path);
                }
            }
            frames_total += BLOCK_FRAMES as u64;
            blocks_written += 1;
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let remaining =
            ((blocks_written + 1) * BLOCK_NANOS).saturating_sub(clock.elapsed().as_nanos());
        std::thread::sleep(Duration::from_nanos(remaining.min(BLOCK_NANOS) as u64));
    }
    let received = mixer.lock().unwrap().received();
    finalize_float_wav(system_file, &system_path, frames_total, received.0);
    finalize_float_wav(mic_file, &mic_path, frames_total, received.1);
}

fn stereo_f32_bytes(frames: &[[f32; 2]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(frames.len() * 8);
    for [left, right] in frames {
        bytes.extend_from_slice(&left.to_le_bytes());
        bytes.extend_from_slice(&right.to_le_bytes());
    }
    bytes
}

fn create_float_wav(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut file = std::fs::File::create(path)?;
    write_float_wav_header(&mut file, 0)?;
    Ok(file)
}

fn finalize_float_wav(
    mut file: Option<std::fs::File>,
    path: &std::path::Path,
    frames: u64,
    received: u64,
) {
    use std::io::{Seek, SeekFrom};
    if received == 0 {
        drop(file);
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Some(file) = file.as_mut() {
        let data_bytes = frames.saturating_mul(8).min(u32::MAX as u64) as u32;
        if file.seek(SeekFrom::Start(0)).is_ok() {
            let _ = write_float_wav_header(file, data_bytes);
        }
    }
}

fn write_float_wav_header(file: &mut std::fs::File, data_bytes: u32) -> std::io::Result<()> {
    use std::io::Write;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&kelios_audio::MIX_RATE.to_le_bytes());
    header.extend_from_slice(&(kelios_audio::MIX_RATE * 8).to_le_bytes());
    header.extend_from_slice(&8u16.to_le_bytes());
    header.extend_from_slice(&32u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    file.write_all(&header)
}

fn spawn_demo_thread(
    schedule: Vec<(u64, usize)>,
    epoch: Instant,
    tx: Sender<kelios_hotkeys::HotkeyEvent>,
    stop: Arc<AtomicBool>,
) -> Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("kelios-demo".into())
        .spawn(move || {
            for (at_ms, preset_index) in schedule {
                let target = epoch + Duration::from_millis(at_ms);
                let now = Instant::now();
                if target > now && stop.load(Ordering::Relaxed) {
                    return;
                }
                if target > now {
                    std::thread::sleep(target - now);
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                info!("demo toggle: preset index {preset_index} at t={at_ms}ms");
                let _ = tx.send(kelios_hotkeys::HotkeyEvent { preset_index });
            }
        })
        .context("failed to spawn demo thread")
}

const NANOS_PER_SECOND: u128 = 1_000_000_000;

fn frame_count_for_duration(elapsed: Duration, fps: u32) -> u64 {
    let count = elapsed.as_nanos() * fps.max(1) as u128 / NANOS_PER_SECOND;
    count.min(u64::MAX as u128) as u64
}

fn frame_duration(ordinal: u64, fps: u32) -> Duration {
    let nanos = ordinal as u128 * NANOS_PER_SECOND / fps.max(1) as u128;
    Duration::from_nanos(nanos.min(u64::MAX as u128) as u64)
}

#[allow(clippy::too_many_arguments)]
fn run_transform(
    clock: MediaClock,
    frame_rx: Receiver<kelios_capture::CapturedFrame>,
    enc_tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    stats: EngineStats,
    zoom_state: Arc<Mutex<ZoomState>>,
    status_scale: Arc<Mutex<f32>>,
    cursor: Arc<Mutex<CursorSample>>,
    clicks: kelios_capture::ClickQueue,
    cam: Option<CamFeed>,
    follow: FollowParams,
    source: (u32, u32),
    source_fps: u32,
    preview: RecordingPreviewSlot,
) -> Result<()> {
    let mut transformer = transform::WgpuTransformer::new(source.0, source.1)?;
    let (src_w, src_h) = (source.0 as f32, source.1 as f32);
    let mut focus = kelios_focus::Vec2::new(src_w * 0.5, src_h * 0.5);
    let mut last_advance_ms: Option<u64> = None;
    let mut pip_current = kelios_focus::PipCorner::BottomRight;
    let mut prepared_cam: Option<kelios_cam::CamFrame> = None;
    let mut ripples: Vec<kelios_capture::ClickEvent> = Vec::new();

    // Constant-fps output: WGC is change-driven (a static screen produces no
    // frames), so the transform paces emissions at exactly `fps` and
    // duplicates the latest captured frame when nothing new arrived. Without
    // this the video timeline would compress on idle stretches.
    let mut last_frame: Option<kelios_capture::CapturedFrame> = None;
    let mut frames_emitted = 0u64;
    let mut fresh_since_emit = false;
    let mut source_disconnected = false;
    let mut preview_sequence = 0u64;
    let mut last_preview_ms = 0u64;

    loop {
        if paused.load(Ordering::Acquire) {
            match frame_rx.recv_timeout(Duration::from_millis(25)) {
                Ok(frame) => last_frame = Some(frame),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => source_disconnected = true,
            }
            clicks.lock().unwrap().clear();
            if stop.load(Ordering::Relaxed) || source_disconnected {
                break;
            }
            continue;
        }
        let timeout =
            frame_duration(frames_emitted + 1, source_fps).saturating_sub(clock.elapsed());
        match frame_rx.recv_timeout(timeout) {
            Ok(frame) => {
                fresh_since_emit = true;
                last_frame = Some(frame);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                source_disconnected = true;
            }
        }

        let due = frame_count_for_duration(clock.elapsed(), source_fps);
        if due <= frames_emitted || last_frame.is_none() {
            if stop.load(Ordering::Relaxed) || source_disconnected {
                break;
            }
            continue;
        }
        // One transform represents the freshest content. If processing was
        // delayed, duplicate that result for every missing presentation slot
        // so CFR duration remains tied to wall time instead of running fast.
        let emit_count = due - frames_emitted;

        let now = clock.elapsed().as_millis() as u64;

        // Follow: advance toward the latest cursor sample once per emission.
        // The focus keeps converging toward the last known cursor position
        // even while the mouse is idle (no fresh samples arrive), and the
        // step's dt is emit-to-emit time — deriving it from cursor-sample
        // timestamps caused freeze-while-idle then snap-on-move stutter.
        let sample = *cursor.lock().unwrap();
        if sample.updated_ms > 0 {
            let dt = match last_advance_ms {
                Some(prev) => now.saturating_sub(prev).clamp(1, 100) as f32,
                None => 16.0,
            };
            focus = advance_follow(
                focus,
                kelios_focus::Vec2::new(sample.x, sample.y),
                follow,
                dt,
            );
            last_advance_ms = Some(now);
        }

        let scale = zoom_state.lock().unwrap().scale_at(now as f64);
        *status_scale.lock().unwrap() = scale;
        let crop = crop_rect(src_w, src_h, focus, scale);

        let frame = last_frame.as_ref().unwrap();
        // Fast path: no zoom → pass the captured frame straight through.
        let mut out = if crop.w >= src_w && crop.h >= src_h {
            frame.data.clone()
        } else {
            transformer.process(&frame.data, crop)?
        };
        // Webcam PiP under the cursor overlay: latest frame only, placed
        // per the configured corner (`Auto` avoids the zoom focus).
        if let Some(feed) = cam.as_ref() {
            let raw = feed.slot.lock().unwrap().clone();
            if let Some(raw) = raw {
                if let Some(requested_width) = feed.pip_width {
                    let max_width = (source.0 * 2 / 5).max(64);
                    let width = requested_width.clamp(64, max_width);
                    let height = if feed.circle {
                        width
                    } else {
                        (width * 9 / 16).max(36)
                    };
                    let stale = prepared_cam.as_ref().is_none_or(|frame| {
                        frame.sequence != raw.sequence
                            || frame.width != width
                            || frame.height != height
                    });
                    if stale {
                        prepared_cam = kelios_cam::resize_bgra_frame(&raw, width, height);
                    }
                } else {
                    prepared_cam = Some(raw);
                }
            }
            if let Some(cf) = prepared_cam.as_ref() {
                let (px, py) = match feed.placement {
                    CameraPlacement::Corner(corner) => {
                        pip_current = kelios_focus::resolve_pip_corner(
                            src_w,
                            src_h,
                            focus,
                            cf.width as f32,
                            cf.height as f32,
                            24.0,
                            corner,
                            pip_current,
                        );
                        kelios_focus::pip_position(
                            src_w,
                            src_h,
                            cf.width as f32,
                            cf.height as f32,
                            24.0,
                            pip_current,
                        )
                    }
                    CameraPlacement::Absolute { x, y } => (
                        x.clamp(0, source.0.saturating_sub(cf.width) as i32) as f32,
                        y.clamp(0, source.1.saturating_sub(cf.height) as i32) as f32,
                    ),
                };
                transform::overlay_pip(
                    &mut out,
                    source.0,
                    source.1,
                    &cf.data,
                    px as u32,
                    py as u32,
                    cf.width,
                    cf.height,
                    if feed.circle { cf.width / 2 } else { 16 },
                    3,
                );
            }
        }
        // Crisp cursor overlay (reference behavior): capture hides the OS
        // cursor, so this vector arrow — scaled with the zoom — is the only
        // cursor in the recording. Skipped until the first cursor sample.
        if sample.updated_ms > 0 {
            // The overlay is drawn at the raw sample: the cursor is the
            // truth and must sit exactly on the real mouse. Only the camera
            // (the crop rect, via `focus` above) trails with a delay.
            let pos = cursor_output_pos(
                src_w,
                src_h,
                crop,
                kelios_focus::Vec2::new(sample.x, sample.y),
            );
            transform::overlay_cursor(
                &mut out,
                source.0,
                source.1,
                pos.x,
                pos.y,
                scale,
                sample.pixel_scale,
                sample.kind,
            );
        }
        // Click ripples: drain new presses, drop expired ones, draw the
        // rest. Positions are source-space (glued to the content) and map
        // through the current crop, so rings track correctly while zoomed.
        {
            let mut q = clicks.lock().unwrap();
            while let Some(mut e) = q.pop_front() {
                // Capture timestamps use wall time; normalize new clicks to
                // the pause-aware media clock before adding them to output.
                e.pressed_ms = now;
                if now.saturating_sub(e.pressed_ms) <= transform::RIPPLE_DURATION_MS {
                    ripples.push(e);
                }
            }
        }
        ripples.retain(|e| now.saturating_sub(e.pressed_ms) <= transform::RIPPLE_DURATION_MS);
        for e in &ripples {
            let rp = cursor_output_pos(src_w, src_h, crop, kelios_focus::Vec2::new(e.x, e.y));
            let progress =
                now.saturating_sub(e.pressed_ms) as f32 / transform::RIPPLE_DURATION_MS as f32;
            transform::overlay_ripple(&mut out, source.0, source.1, rp.x, rp.y, progress);
        }
        // Monitoring is deliberately capped independently from recording.
        // This keeps binary IPC and canvas uploads bounded while displaying
        // the exact composited frame that is about to enter the encoder.
        if preview_sequence == 0 || now.saturating_sub(last_preview_ms) >= 83 {
            preview_sequence = preview_sequence.wrapping_add(1);
            if let Some(frame) = make_recording_preview(&out, source.0, source.1, preview_sequence)
            {
                *preview.lock().unwrap_or_else(|value| value.into_inner()) = Some(frame);
                last_preview_ms = now;
            }
        }
        for slot in 0..emit_count {
            let data = if slot + 1 == emit_count {
                std::mem::take(&mut out)
            } else {
                out.clone()
            };
            if enc_tx.send(EncodedFrame { data }).is_err() {
                return Ok(());
            }
        }
        stats
            .frames_encoded
            .fetch_add(emit_count, Ordering::Relaxed);
        let duplicates = emit_count.saturating_sub(u64::from(fresh_since_emit));
        stats
            .frames_duplicated
            .fetch_add(duplicates, Ordering::Relaxed);
        frames_emitted = due;
        fresh_since_emit = false;
        if stop.load(Ordering::Relaxed) || source_disconnected {
            break;
        }
    }
    info!(
        "transform stopped: {} encoded ({} duplicated), {} dropped in transit",
        stats.frames_encoded.load(Ordering::Relaxed),
        stats.frames_duplicated.load(Ordering::Relaxed),
        stats.frames_dropped_transform.load(Ordering::Relaxed)
    );
    Ok(())
}

fn make_recording_preview(
    bgra: &[u8],
    source_width: u32,
    source_height: u32,
    sequence: u64,
) -> Option<RecordingPreviewFrame> {
    const MAX_WIDTH: u32 = 1280;
    const MAX_HEIGHT: u32 = 720;
    let expected_len = usize::try_from(source_width)
        .ok()?
        .checked_mul(usize::try_from(source_height).ok()?)?
        .checked_mul(4)?;
    if source_width == 0 || source_height == 0 || bgra.len() != expected_len {
        return None;
    }
    let scale = (MAX_WIDTH as f64 / source_width as f64)
        .min(MAX_HEIGHT as f64 / source_height as f64)
        .min(1.0);
    let width = (source_width as f64 * scale).round().max(1.0) as u32;
    let height = (source_height as f64 * scale).round().max(1.0) as u32;
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let source_columns = (0..width)
        .map(|x| (u64::from(x) * u64::from(source_width) / u64::from(width)) as usize * 4)
        .collect::<Vec<_>>();
    for y in 0..height {
        let source_y = (u64::from(y) * u64::from(source_height) / u64::from(height)) as usize;
        let source_row = source_y * source_width as usize * 4;
        let destination_row = y as usize * width as usize * 4;
        for (x, source_column) in source_columns.iter().copied().enumerate() {
            let source_index = source_row + source_column;
            let destination_index = destination_row + x * 4;
            rgba[destination_index] = bgra[source_index + 2];
            rgba[destination_index + 1] = bgra[source_index + 1];
            rgba[destination_index + 2] = bgra[source_index];
            rgba[destination_index + 3] = bgra[source_index + 3];
        }
    }
    Some(RecordingPreviewFrame {
        data: Arc::from(rgba),
        width,
        height,
        sequence,
    })
}

#[cfg(test)]
mod pacing_tests {
    use super::*;

    #[test]
    fn frame_count_tracks_wall_clock_without_millisecond_rounding() {
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 24), 24);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 60), 60);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 144), 144);
        assert_eq!(frame_count_for_duration(Duration::from_millis(500), 75), 37);
    }

    #[test]
    fn recording_preview_converts_bgra_to_rgba() {
        let frame = make_recording_preview(&[1, 2, 3, 255, 4, 5, 6, 128], 2, 1, 7).unwrap();
        assert_eq!((frame.width, frame.height, frame.sequence), (2, 1, 7));
        assert_eq!(&*frame.data, &[3, 2, 1, 255, 6, 5, 4, 128]);
    }

    #[test]
    fn recording_preview_rejects_malformed_frames() {
        assert!(make_recording_preview(&[0; 7], 2, 1, 1).is_none());
        assert!(make_recording_preview(&[], 0, 0, 1).is_none());
    }

    #[test]
    fn frame_durations_preserve_fractional_intervals() {
        assert_eq!(frame_duration(60, 60), Duration::from_secs(1));
        assert_eq!(frame_duration(144, 144), Duration::from_secs(1));
    }

    #[test]
    fn media_clock_excludes_paused_time() {
        let clock = MediaClock::new(Instant::now());
        clock.pause();
        let paused_at = clock.elapsed();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.elapsed(), paused_at);
        clock.resume();
        std::thread::sleep(Duration::from_millis(5));
        assert!(clock.elapsed() > paused_at);
    }
}
