use super::*;
use crate::camera_timeline::CameraLayoutTimeline;

fn attach_auto_zoom(
    project: &mut ProjectManifest,
    settings: kelios_project::AutoZoomSettings,
    mut interactions: Vec<kelios_project::InteractionEvent>,
) {
    // Keep metadata bounded to the actual saved duration, not shutdown time.
    for event in &mut interactions { event.at_ticks = event.at_ticks.min(project.duration_ticks); }
    interactions.sort_by_key(|event| event.at_ticks);
    project.pointer_overlay = settings.enabled;
    project.auto_zoom =
        kelios_project::AutoZoomPlan::generate(settings, &interactions, project.duration_ticks);
    project.interactions = interactions;
}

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

    pub fn microphone_enabled(&self) -> bool {
        self.audio_mic_enabled
    }

    pub fn microphone_muted(&self) -> bool {
        self.audio_mic_enabled
            && self
                .audio_mixer
                .as_ref()
                .map(|mixer| {
                    mixer
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .mic_muted()
                })
                .unwrap_or(false)
    }

    pub fn set_microphone_muted(&mut self, muted: bool) -> bool {
        let Some(mixer) = self.audio_mixer.as_ref().filter(|_| self.audio_mic_enabled) else {
            return false;
        };
        mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .set_mic_muted(muted);
        true
    }

    pub fn set_microphone_enabled(&mut self, enabled: bool) -> Result<bool> {
        if self.audio_mic_enabled == enabled {
            return Ok(false);
        }
        let mixer = self
            .audio_mixer
            .as_ref()
            .cloned()
            .context("recording audio pipeline is unavailable")?;
        if enabled {
            let source_stop = Arc::new(AtomicBool::new(false));
            let capture = match kelios_audio::spawn_microphone_capture(
                self.audio_mic_device.clone(),
                mixer.clone(),
                source_stop.clone(),
                self.paused.clone(),
                self.mic_level.clone(),
                kelios_audio::VoiceProcessing::Off,
            ) {
                Ok(capture) => capture,
                Err(error) => {
                    source_stop.store(true, Ordering::Release);
                    return Err(error);
                }
            };
            mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .set_mic_enabled(true);
            self.mic_joins = capture.joins;
            self.voice_processing_health = capture.health;
            self.mic_stop = Some(source_stop);
            self.audio_mic_enabled = true;
            if self.separate_media
                && let Some(project_dir) = self.project_dir.as_ref()
                && !self
                    .audio_tracks
                    .iter()
                    .any(|(kind, _)| *kind == TrackKind::Microphone)
            {
                self.audio_tracks
                    .push((TrackKind::Microphone, project_dir.join("microphone.wav")));
            }
        } else {
            if let Some(stop) = self.mic_stop.take() {
                stop.store(true, Ordering::Release);
            }
            for join in self.mic_joins.drain(..) {
                let _ = join.join();
            }
            mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .set_mic_enabled(false);
            self.audio_mic_enabled = false;
        }
        Ok(true)
    }

    pub fn microphone_device(&self) -> Option<&str> {
        self.audio_mic_device.as_deref()
    }

    pub fn set_microphone_device(&mut self, device: Option<String>) -> Result<bool> {
        if !self.audio_mic_enabled {
            self.audio_mic_device = device;
            return self.set_microphone_enabled(true);
        }
        if self.audio_mic_device == device {
            return Ok(false);
        }
        let Some(mixer) = self.audio_mixer.as_ref().cloned() else {
            return Ok(false);
        };
        if let Some(stop) = self.mic_stop.take() {
            stop.store(true, Ordering::Release);
        }
        for join in self.mic_joins.drain(..) {
            let _ = join.join();
        }
        mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear_mic_queued();
        let source_stop = Arc::new(AtomicBool::new(false));
        let capture = kelios_audio::spawn_microphone_capture(
            device.clone(),
            mixer,
            source_stop.clone(),
            self.paused.clone(),
            self.mic_level.clone(),
            kelios_audio::VoiceProcessing::Off,
        )?;
        self.mic_joins = capture.joins;
        self.voice_processing_health = capture.health;
        self.mic_stop = Some(source_stop);
        self.audio_mic_device = device;
        Ok(true)
    }

    pub fn system_audio_enabled(&self) -> bool {
        self.audio_system_enabled
    }

    pub fn system_audio_muted(&self) -> bool {
        self.audio_system_enabled
            && self
                .audio_mixer
                .as_ref()
                .map(|mixer| {
                    mixer
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .system_muted()
                })
                .unwrap_or(false)
    }

    pub fn set_system_audio_muted(&mut self, muted: bool) -> bool {
        let Some(mixer) = self
            .audio_mixer
            .as_ref()
            .filter(|_| self.audio_system_enabled)
        else {
            return false;
        };
        mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .set_system_muted(muted);
        true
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
    pub fn stop_without_voice_processing(mut self) -> Result<RecordingOutput> {
        self.voice_processing = kelios_audio::VoiceProcessing::Off;
        self.stop()
    }

    pub fn stop(mut self) -> Result<RecordingOutput> {
        // Stop and drain microphone capture before stopping the clock-paced
        // writer, so queued audio and speech-model lookahead reach the final file.
        if let Some(stop) = self.mic_stop.take() {
            stop.store(true, Ordering::Release);
        }
        for join in self.mic_joins.drain(..) {
            let _ = join.join();
        }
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
        let duration_ticks = kelios_project::seconds_to_ticks(screen.duration_s);
        let mut audio_processing_warning = None;
        let interactions = self
            .interactions
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .copied()
            .filter(|event| event.at_ticks <= duration_ticks)
            .collect::<Vec<_>>();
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
            attach_auto_zoom(&mut project, self.auto_zoom, interactions.clone());
            project.cursor_size_percent = self.cursor_size_percent;
            add_manifest_track(
                &mut project,
                TrackKind::Screen,
                &screen.output_path,
                project_root,
            )?;
            if screen.has_audio {
                let mut audio_path = screen.output_path.clone();
                #[cfg(target_os = "windows")]
                if self.voice_processing != kelios_audio::VoiceProcessing::Off {
                    let mic = project_root.join(format!("{project_id}-microphone-raw.wav"));
                    let system = project_root.join(format!("{project_id}-system-raw.wav"));
                    let cleaned = project_root.join(format!("{project_id}-audio-clean.wav"));
                    let system_received = self.audio_mixer.as_ref().map(|mixer| mixer.lock().unwrap().received().0).unwrap_or(0);
                    if system_received > 0 && !system.exists() {
                        audio_processing_warning = Some("Voice cleanup unavailable: the raw system-audio stem could not be saved. Original mixed audio was kept.".into());
                    } else if mic.exists() {
                        match kelios_audio::process_recorded_microphone(&mic, &cleaned, system.exists().then_some(system.as_path()), self.voice_processing, self.noise_suppression) {
                            Ok(()) => audio_path = cleaned,
                            Err(error) => audio_processing_warning = Some(format!("Voice cleanup failed; original audio was kept. {error:#}")),
                        }
                    } else if self.audio_mic_enabled {
                        audio_processing_warning = Some("Voice cleanup unavailable: the raw microphone stem could not be saved. Original audio was kept.".into());
                    }
                }
                let waveform = match kelios_encode::summarize_media_audio(&audio_path) {
                    Ok(waveform) => waveform,
                    Err(error) => {
                        tracing::warn!("could not generate combined audio waveform: {error:#}");
                        None
                    }
                };
                let relative =
                    audio_path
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
                audio_processing_warning,
                project,
            });
        }

        let project_dir = self
            .project_dir
            .context("separate-media project directory missing")?;
        if !self
            .audio_tracks
            .iter()
            .any(|(kind, _)| *kind == TrackKind::Microphone)
        {
            let _ = std::fs::remove_file(project_dir.join("microphone.wav"));
        }
        let project_id = project_dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("kelios-project");
        let mut manifest = ProjectManifest::new(project_id, screen.duration_s, screen.fps);
        attach_auto_zoom(&mut manifest, self.auto_zoom, interactions);
        manifest.cursor_size_percent = self.cursor_size_percent;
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
                    manifest.set_camera_mask(self.camera_mask);
                    manifest.set_camera_composition(self.camera_composition);
                    if let Some(timeline) = self.camera_layout_timeline.as_ref() {
                        timeline.apply(&mut manifest);
                    }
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
        let annotation_document = self.annotations.document();
        if !annotation_document.snapshots.is_empty() {
            let annotation_path = project_dir.join("annotations.json");
            write_annotation_document(&annotation_path, &annotation_document)
                .context("could not save annotation track")?;
            add_manifest_track(
                &mut manifest,
                TrackKind::Annotations,
                &annotation_path,
                &project_dir,
            )?;
        }
        // Commit a recoverable raw project before potentially lengthy cleanup.
        // Only publish the derived audio in a second atomic manifest write.
        crate::session::write_recording_manifest(&project_dir, &manifest)?;
        #[cfg(target_os = "windows")]
        if self.voice_processing != kelios_audio::VoiceProcessing::Off {
            if let Some((_, microphone)) = self.audio_tracks.iter().find(|(kind, path)| *kind == TrackKind::Microphone && path.exists()) {
                let cleaned = project_dir.join("microphone-clean.wav");
                let result = (|| -> Result<ProjectManifest> {
                    kelios_audio::process_recorded_microphone(microphone, &cleaned, None, self.voice_processing, self.noise_suppression)?;
                    let mut processed = manifest.clone();
                    let asset_id = processed.tracks.iter().find(|track| track.kind == TrackKind::Microphone)
                        .and_then(|track| track.clips.first()).context("microphone track is unavailable")?.asset_id.clone();
                    let mut original = processed.assets.iter().find(|asset|asset.id==asset_id).context("microphone asset is unavailable")?.clone();
                    original.id=format!("{asset_id}-original"); original.generated=true;
                    processed.original_audio_assets.insert(asset_id.clone(),original.id.clone());
                    processed.assets.push(original);
                    let asset = processed.assets.iter_mut().find(|asset| asset.id == asset_id).context("microphone asset is unavailable")?;
                    asset.relative_path = "microphone-clean.wav".into();
                    let mut reader = std::io::BufReader::new(std::fs::File::open(&cleaned)?);
                    if let Ok(waveform) = summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND) { processed.set_track_waveform(TrackKind::Microphone, waveform); }
                    crate::session::write_recording_manifest(&project_dir, &processed)?;
                    Ok(processed)
                })();
                match result {
                    Ok(processed) => manifest = processed,
                    Err(error) => audio_processing_warning = Some(format!("Voice cleanup failed; the original project and microphone audio were kept. {error:#}")),
                }
            }
        }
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
            audio_processing_warning,
            project: manifest,
        })
    }
}
