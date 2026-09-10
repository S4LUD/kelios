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
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use crossbeam_channel::{bounded, Receiver, RecvTimeoutError, Sender};
use kelios_capture::{CaptureConfig, CursorSample};
use kelios_encode::{EncodeConfig, EncodedFrame};
use kelios_focus::{advance_follow, crop_rect, cursor_output_pos, Curve, FollowParams, ZoomState};
use tracing::info;

/// Audio device listing/selection (surfaced for the settings UI).
pub use kelios_audio::{list_devices, AudioDevice};
/// Native screen/window target discovery and validation for the shell.
pub use kelios_capture::{
    capture_source_thumbnail, list_capture_sources, resolve_capture_target, resolve_region_target,
    CaptureSource, CaptureSourceKind, CaptureTarget,
};
/// Camera device listing (surfaced for the settings UI).
pub use kelios_cam::{list_cameras, CameraDevice};
pub use kelios_encode::{OutputFormat, RecordingOutput};
/// PiP corner type (surfaced for the settings UI).
pub use kelios_focus::PipCorner;

/// Persistent microphone-meter API surfaced for the Tauri shell.
pub use kelios_audio::{load_level as load_audio_level, shared_level, MicMeterHandle, SharedLevel};

pub fn spawn_mic_meter(device: Option<String>) -> Result<MicMeterHandle> {
    kelios_audio::spawn_mic_meter(device)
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
    pub transition_ms: f32,
    pub follow_smoothing: f32,
    pub dead_zone_px: f32,
    /// Capture microphone audio (mixed with system audio when both on).
    pub audio_mic: bool,
    /// Capture desktop (loopback) audio.
    pub audio_system: bool,
    /// Explicit mic endpoint ID (`None` = Windows default).
    pub audio_mic_device: Option<String>,
    /// Explicit system endpoint ID (`None` = Windows default).
    pub audio_system_device: Option<String>,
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

/// Live zoom status for UI / status reporting.
#[derive(Clone)]
pub struct ZoomStatus {
    pub active: Arc<AtomicBool>,
    pub scale: Arc<Mutex<f32>>,
    pub preset_id: Arc<Mutex<String>>,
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
    /// Effective output rate after encoder capability fallback.
    pub fps: u32,
    pub epoch: Instant,
    capture: Option<kelios_capture::CaptureHandle>,
    encoder: Option<kelios_encode::EncoderHandle>,
    toggles: Option<ToggleControl>,
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn elapsed_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// Frames encoded so far.
    pub fn frames_encoded(&self) -> u64 {
        self.stats.frames_encoded.load(Ordering::Relaxed)
    }

    pub fn failure(&self) -> Option<String> {
        self.encoder.as_ref().and_then(|encoder| encoder.failure())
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
        if let Some(capture) = self.capture.take() {
            capture.stop();
        }
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
        let encoder = self.encoder.take().context("encoder already finalized")?;
        encoder.finalize()
    }
}

/// Starts a recording pipeline for the selected display, window, or region.
///
/// Returns once capture is live (WGC initialized) — the transform and
/// encoder keep running on their own threads.
pub fn start(config: EngineConfig) -> Result<EngineHandle> {
    let stop = Arc::new(AtomicBool::new(false));

    // Software-encode fallback caps to 30 fps (plan §3.2 rule 2); hardware
    // encoders take the requested fps as-is. Probing also warms the cached
    // backend detection the encoder thread would do anyway.
    let backend = kelios_encode::preflight(&config.out_dir)?;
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

    std::fs::create_dir_all(&config.out_dir)
        .with_context(|| format!("create_dir_all {}", config.out_dir.display()))?;

    // Toggle source: global hotkeys or a scripted demo schedule.
    let (toggle_tx, toggle_rx) = bounded::<kelios_hotkeys::HotkeyEvent>(16);
    let toggles = match config.toggles {
        ToggleSource::None => None,
        ToggleSource::Hotkeys => match kelios_hotkeys::spawn_hotkey_thread(toggle_tx, stop.clone())
        {
            Ok(handle) => Some(ToggleControl::Hotkeys(handle)),
            Err(err) => {
                // Don't leak the already-live capture thread.
                capture.stop();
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
    let control_epoch = epoch;
    let control_join = std::thread::Builder::new()
        .name("kelios-zoom-ctl".into())
        .spawn(move || {
            let mut manual_on = false;
            while !control_stop.load(Ordering::Relaxed) {
                match toggle_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => {
                        let preset = &kelios_hotkeys::M0_PRESETS[event.preset_index];
                        let now = control_epoch.elapsed().as_millis() as u64;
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
    let audio_pcm: Option<PathBuf> = if config.audio_mic || config.audio_system {
        let mixer = Arc::new(Mutex::new(kelios_audio::Mixer::new(
            config.audio_system,
            config.audio_mic,
        )));
        extra_joins.extend(kelios_audio::spawn_audio_capture(
            kelios_audio::AudioSources {
                system: config.audio_system,
                mic: config.audio_mic,
                system_device: config.audio_system_device.clone(),
                mic_device: config.audio_mic_device.clone(),
            },
            mixer.clone(),
            stop.clone(),
            mic_level.clone(),
        ));
        let pcm_path = config
            .out_dir
            .join(format!("{}.pcm", config.recording_name));
        let (writer_mixer, writer_stop, writer_path, writer_epoch) =
            (mixer.clone(), stop.clone(), pcm_path.clone(), epoch);
        extra_joins.push(
            std::thread::Builder::new()
                .name("kelios-audio-writer".into())
                .spawn(move || {
                    run_audio_writer(writer_path, writer_mixer, writer_stop, writer_epoch)
                })
                .expect("failed to spawn audio writer thread"),
        );
        Some(pcm_path)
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

    let encoder = kelios_encode::spawn_encoder(
        EncodeConfig {
            width: source.0,
            height: source.1,
            fps,
            out_dir: config.out_dir.clone(),
            recording_name: config.recording_name.clone(),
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
    let transform_cam = cam_feed.clone();
    let transform_stop = stop.clone();
    let transform_epoch = epoch;
    let transform_follow = FollowParams {
        smoothing: config.follow_smoothing,
        dead_zone_px: config.dead_zone_px,
    };
    let transform_join = std::thread::Builder::new()
        .name("kelios-transform".into())
        .spawn(move || {
            let result = run_transform(
                transform_epoch,
                frame_rx,
                enc_tx,
                transform_stop,
                transform_stats,
                transform_zoom,
                transform_status_scale,
                transform_cursor,
                transform_clicks,
                transform_cam,
                transform_follow,
                source,
                fps,
            );
            // Transform failures are logged; the encoder still gets a clean
            // channel close so the recording finalizes with what was made.
            if let Err(err) = result {
                tracing::error!("transform thread failed: {err:#}");
            }
        })?;

    let mut joins = vec![control_join, transform_join];
    joins.extend(extra_joins);
    Ok(EngineHandle {
        stats: engine_stats,
        zoom: zoom_status,
        mic_level,
        fps,
        epoch,
        capture: Some(capture),
        encoder: Some(encoder),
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
    epoch: Instant,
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
        let blocks_due = epoch.elapsed().as_nanos() / BLOCK_NANOS;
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
        let remaining = next_nanos.saturating_sub(epoch.elapsed().as_nanos());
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

fn due_frame_count(epoch: Instant, fps: u32) -> u64 {
    frame_count_for_duration(epoch.elapsed(), fps)
}

fn frame_count_for_duration(elapsed: Duration, fps: u32) -> u64 {
    let count = elapsed.as_nanos() * fps.max(1) as u128 / NANOS_PER_SECOND;
    count.min(u64::MAX as u128) as u64
}

fn frame_deadline(epoch: Instant, ordinal: u64, fps: u32) -> Instant {
    let nanos = ordinal as u128 * NANOS_PER_SECOND / fps.max(1) as u128;
    epoch + Duration::from_nanos(nanos.min(u64::MAX as u128) as u64)
}

#[allow(clippy::too_many_arguments)]
fn run_transform(
    epoch: Instant,
    frame_rx: Receiver<kelios_capture::CapturedFrame>,
    enc_tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    stats: EngineStats,
    zoom_state: Arc<Mutex<ZoomState>>,
    status_scale: Arc<Mutex<f32>>,
    cursor: Arc<Mutex<CursorSample>>,
    clicks: kelios_capture::ClickQueue,
    cam: Option<CamFeed>,
    follow: FollowParams,
    source: (u32, u32),
    source_fps: u32,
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

    loop {
        let next_emit = frame_deadline(epoch, frames_emitted + 1, source_fps);
        let timeout = next_emit.saturating_duration_since(Instant::now());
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

        let due = due_frame_count(epoch, source_fps);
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

        let now = epoch.elapsed().as_millis() as u64;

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
                    &mut out, source.0, source.1, &cf.data, px as u32, py as u32, cf.width,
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
                sample.kind,
            );
        }
        // Click ripples: drain new presses, drop expired ones, draw the
        // rest. Positions are source-space (glued to the content) and map
        // through the current crop, so rings track correctly while zoomed.
        {
            let mut q = clicks.lock().unwrap();
            while let Some(e) = q.pop_front() {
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
    fn frame_deadlines_preserve_fractional_intervals() {
        let epoch = Instant::now();
        assert_eq!(
            frame_deadline(epoch, 60, 60).duration_since(epoch),
            Duration::from_secs(1)
        );
        assert_eq!(
            frame_deadline(epoch, 144, 144).duration_since(epoch),
            Duration::from_secs(1)
        );
    }
}
