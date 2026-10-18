use super::*;
use crate::camera_timeline::CameraLayoutTimeline;

#[path = "control/audio.rs"]
mod audio;
#[path = "control/finalization.rs"]
mod finalization;
#[path = "control/smart_zoom.rs"]
pub(super) mod smart_zoom;

#[derive(Clone)]
pub(super) struct MediaClock {
    pub(super) state: Arc<Mutex<MediaClockState>>,
}

pub(super) struct MediaClockState {
    pub(super) epoch: Option<Instant>,
    pub(super) paused_at: Option<Instant>,
    pub(super) paused_total: Duration,
}

impl MediaClock {
    #[cfg(test)]
    pub(super) fn new(epoch: Instant) -> Self {
        Self {
            state: Arc::new(Mutex::new(MediaClockState {
                epoch: Some(epoch),
                paused_at: None,
                paused_total: Duration::ZERO,
            })),
        }
    }

    /// Creates an armed clock that remains at zero while capture, transforms,
    /// encoders, and sidecar writers warm up.
    pub(super) fn stopped() -> Self {
        Self {
            state: Arc::new(Mutex::new(MediaClockState {
                epoch: None,
                paused_at: None,
                paused_total: Duration::ZERO,
            })),
        }
    }

    /// Releases every timeline consumer from the same zero point.
    pub(super) fn start(&self) -> Instant {
        let mut state = self.state.lock().unwrap();
        *state.epoch.get_or_insert_with(Instant::now)
    }

    pub(super) fn is_started(&self) -> bool {
        self.state.lock().unwrap().epoch.is_some()
    }

    pub(super) fn elapsed(&self) -> Duration {
        let state = self.state.lock().unwrap();
        let Some(epoch) = state.epoch else {
            return Duration::ZERO;
        };
        let end = state.paused_at.unwrap_or_else(Instant::now);
        end.saturating_duration_since(epoch)
            .saturating_sub(state.paused_total)
    }

    pub(super) fn pause(&self) {
        let mut state = self.state.lock().unwrap();
        if state.epoch.is_some() && state.paused_at.is_none() {
            state.paused_at = Some(Instant::now());
        }
    }

    pub(super) fn resume(&self) {
        let mut state = self.state.lock().unwrap();
        if let Some(paused_at) = state.paused_at.take() {
            state.paused_total += paused_at.elapsed();
        }
    }
}

/// Control for the toggle source (hotkeys or demo schedule).
pub(super) enum ToggleControl {
    Hotkeys(kelios_hotkeys::HotkeyHandle),
    Demo {
        join: JoinHandle<()>,
        stop: Arc<AtomicBool>,
    },
}

impl ToggleControl {
    pub(super) fn stop(self) {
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
    pub(super) zoom_state: Arc<Mutex<ZoomState>>,
    /// Live level from the recorder's existing microphone stream.
    pub mic_level: SharedLevel,
    /// Live level from the recorder's existing system-audio stream.
    pub system_level: SharedLevel,
    /// Effective output rate after encoder capability fallback.
    pub fps: u32,
    /// Downscaled, throttled copy of the exact frame sent to the encoder.
    pub preview: RecordingPreviewSlot,
    pub(super) live_preview_enabled: Arc<AtomicBool>,
    pub(super) annotations: AnnotationRuntime,
    pub(super) interactions: Arc<Mutex<Vec<kelios_project::InteractionEvent>>>,
    pub(super) auto_zoom: kelios_project::AutoZoomSettings,
    pub(super) smart_zoom_enabled: bool,
    pub(super) cursor_size_percent: u16,
    pub epoch: Instant,
    pub(super) clock: MediaClock,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) capture: Option<kelios_capture::CaptureHandle>,
    pub(super) encoder: Option<kelios_encode::EncoderHandle>,
    pub(super) pipeline_failure: Arc<Mutex<Option<String>>>,
    pub(super) audio_mixer: Option<Arc<Mutex<kelios_audio::Mixer>>>,
    pub(super) audio_mic_enabled: bool,
    pub(super) audio_mic_device: Option<String>,
    pub(super) voice_processing: kelios_audio::VoiceProcessing,
    pub(super) noise_suppression: kelios_audio::NoiseSuppression,
    pub(super) voice_processing_health: kelios_audio::VoiceProcessingHealth,
    pub(super) mic_stop: Option<Arc<AtomicBool>>,
    pub(super) mic_joins: Vec<JoinHandle<()>>,
    pub(super) audio_system_enabled: bool,
    pub(super) camera_enabled: Arc<AtomicBool>,
    pub(super) camera_feed: SharedCamFeed,
    pub(super) source_size: (u32, u32),
    pub(super) capture_bounds: kelios_capture::CaptureRect,
    pub(super) recording_format: OutputFormat,
    pub(super) camera_track: Option<JoinHandle<Result<Option<kelios_encode::RecordingOutput>>>>,
    pub(super) camera_mask: VisualMask,
    pub(super) camera_composition: Option<kelios_project::CompositionRect>,
    pub(super) camera_layout_timeline: Option<CameraLayoutTimeline>,
    pub(super) separate_media: bool,
    pub(super) project_dir: Option<PathBuf>,
    pub(super) audio_tracks: Vec<(TrackKind, PathBuf)>,
    pub(super) toggles: Option<ToggleControl>,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) joins: Vec<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn elapsed_ms(&self) -> u64 {
        self.clock.elapsed().as_millis() as u64
    }

    /// Frames encoded so far.
    pub fn frames_encoded(&self) -> u64 {
        self.stats.frames_encoded.load(Ordering::Relaxed)
    }

    pub fn live_preview_enabled(&self) -> bool {
        self.live_preview_enabled.load(Ordering::Acquire)
    }

    pub fn set_live_preview_enabled(&self, enabled: bool) {
        self.live_preview_enabled.store(enabled, Ordering::Release);
        if !enabled {
            *self
                .preview
                .lock()
                .unwrap_or_else(|value| value.into_inner()) = None;
        }
    }

    pub fn set_zoom(&self, scale: f32) -> bool {
        let preset = match scale {
            value if (value - 1.0).abs() < 0.01 => "-",
            value if (value - 1.5).abs() < 0.01 => "f6",
            value if (value - 2.5).abs() < 0.01 => "f7",
            value if (value - 4.0).abs() < 0.01 => "shift_f8",
            _ => return false,
        };
        let now = self.clock.elapsed().as_millis() as f64;
        self.zoom_state.lock().unwrap().set_target(scale, now);
        self.zoom.active.store(scale > 1.0, Ordering::Release);
        *self.zoom.preset_id.lock().unwrap() = String::from(preset);
        true
    }

    pub fn set_cursor_suppressed(&self, suppressed: bool) {
        if let Some(capture) = self.capture.as_ref() {
            capture.set_cursor_suppressed(suppressed);
        }
    }

    pub fn set_drawing_cursor(&self, active: bool) {
        if let Some(capture) = self.capture.as_ref() {
            capture.set_drawing_cursor(active);
        }
    }

    pub fn replace_annotations(&self, scene: AnnotationScene, committed: bool) -> Result<()> {
        let at_ticks =
            committed.then(|| self.clock.elapsed().as_micros().min(u128::from(u64::MAX)) as u64);
        self.annotations.replace(scene, at_ticks)
    }

    pub fn annotations_visible(&self) -> bool {
        !self
            .annotations
            .scene
            .read()
            .unwrap_or_else(|value| value.into_inner())
            .strokes
            .is_empty()
    }

    pub fn failure(&self) -> Option<String> {
        self.encoder
            .as_ref()
            .and_then(|encoder| encoder.failure())
            .or_else(|| self.pipeline_failure.lock().unwrap().clone())
            .or_else(|| self.voice_processing_health.failure())
    }

    pub fn warning(&self) -> Option<String> {
        self.voice_processing_health.take_warning()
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
}
