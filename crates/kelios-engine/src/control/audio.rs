use super::*;

impl EngineHandle {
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
}
