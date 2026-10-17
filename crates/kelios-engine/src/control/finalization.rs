use super::*;

fn attach_auto_zoom(
    project: &mut ProjectManifest,
    settings: kelios_project::AutoZoomSettings,
    mut interactions: Vec<kelios_project::InteractionEvent>,
) {
    // Keep metadata bounded to the actual saved duration, not shutdown time.
    for event in &mut interactions {
        event.at_ticks = event.at_ticks.min(project.duration_ticks);
    }
    interactions.sort_by_key(|event| event.at_ticks);
    project.pointer_overlay = settings.enabled;
    project.auto_zoom =
        kelios_project::AutoZoomPlan::generate(settings, &interactions, project.duration_ticks);
    project.interactions = interactions;
}

impl EngineHandle {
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
                    let system_received = self
                        .audio_mixer
                        .as_ref()
                        .map(|mixer| mixer.lock().unwrap().received().0)
                        .unwrap_or(0);
                    if system_received > 0 && !system.exists() {
                        audio_processing_warning = Some("Voice cleanup unavailable: the raw system-audio stem could not be saved. Original mixed audio was kept.".into());
                    } else if mic.exists() {
                        match kelios_audio::process_recorded_microphone(
                            &mic,
                            &cleaned,
                            system.exists().then_some(system.as_path()),
                            self.voice_processing,
                            self.noise_suppression,
                        ) {
                            Ok(()) => audio_path = cleaned,
                            Err(error) => {
                                audio_processing_warning = Some(format!(
                                    "Voice cleanup failed; original audio was kept. {error:#}"
                                ))
                            }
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
                let relative = audio_path.strip_prefix(project_root).with_context(|| {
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
            if let Some((_, microphone)) = self
                .audio_tracks
                .iter()
                .find(|(kind, path)| *kind == TrackKind::Microphone && path.exists())
            {
                let cleaned = project_dir.join("microphone-clean.wav");
                let result = (|| -> Result<ProjectManifest> {
                    kelios_audio::process_recorded_microphone(
                        microphone,
                        &cleaned,
                        None,
                        self.voice_processing,
                        self.noise_suppression,
                    )?;
                    let mut processed = manifest.clone();
                    let asset_id = processed
                        .tracks
                        .iter()
                        .find(|track| track.kind == TrackKind::Microphone)
                        .and_then(|track| track.clips.first())
                        .context("microphone track is unavailable")?
                        .asset_id
                        .clone();
                    let mut original = processed
                        .assets
                        .iter()
                        .find(|asset| asset.id == asset_id)
                        .context("microphone asset is unavailable")?
                        .clone();
                    original.id = format!("{asset_id}-original");
                    original.generated = true;
                    processed
                        .original_audio_assets
                        .insert(asset_id.clone(), original.id.clone());
                    processed.assets.push(original);
                    let asset = processed
                        .assets
                        .iter_mut()
                        .find(|asset| asset.id == asset_id)
                        .context("microphone asset is unavailable")?;
                    asset.relative_path = "microphone-clean.wav".into();
                    let mut reader = std::io::BufReader::new(std::fs::File::open(&cleaned)?);
                    if let Ok(waveform) =
                        summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND)
                    {
                        processed.set_track_waveform(TrackKind::Microphone, waveform);
                    }
                    crate::session::write_recording_manifest(&project_dir, &processed)?;
                    Ok(processed)
                })();
                match result {
                    Ok(processed) => manifest = processed,
                    Err(error) => {
                        audio_processing_warning = Some(format!(
                            "Voice cleanup failed; the original project and microphone audio were kept. {error:#}"
                        ))
                    }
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
