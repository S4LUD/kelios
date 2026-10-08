use super::*;
use crate::camera_timeline::CameraLayoutTimeline;

impl EngineHandle {
    pub fn camera_available(&self) -> bool {
        self.camera_feed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some()
    }

    pub fn camera_enabled(&self) -> bool {
        self.camera_available() && self.camera_enabled.load(Ordering::Acquire)
    }

    pub fn set_camera_enabled(&mut self, enabled: bool) -> bool {
        if !self.camera_available() {
            return false;
        }
        self.camera_enabled.store(enabled, Ordering::Release);
        let at_ticks = self.elapsed_ticks();
        if let Some(timeline) = self.camera_layout_timeline.as_mut() {
            timeline.set_enabled(at_ticks, enabled);
        }
        true
    }

    /// Switches every live camera consumer, including a separate camera
    /// track, to the replacement preview without restarting the recording.
    pub fn set_external_camera_slot(&mut self, slot: kelios_cam::CamSlot) -> bool {
        {
            let mut feed = self
                .camera_feed
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(feed) = feed.as_mut() else {
                return false;
            };
            feed.slot = slot;
        }
        self.set_camera_enabled(true)
    }

    pub fn attach_external_camera(&mut self, config: ExternalCameraConfig) -> Result<()> {
        if self.camera_available() {
            self.set_camera_enabled(true);
            return Ok(());
        }
        let (feed, composition) =
            external_camera_feed(&config, self.source_size, self.capture_bounds);
        let camera_track_output = if self.separate_media && self.camera_track.is_none() {
            Some(
                self.project_dir
                    .clone()
                    .context("separate camera output directory is unavailable")?,
            )
        } else {
            None
        };
        *self
            .camera_feed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(feed);
        if let Some(output_dir) = camera_track_output {
            let camera_track = spawn_camera_track(
                self.camera_feed.clone(),
                output_dir,
                self.recording_format,
                self.fps,
                self.clock.clone(),
                self.stop.clone(),
                self.paused.clone(),
            );
            match camera_track {
                Ok(camera_track) => self.camera_track = Some(camera_track),
                Err(error) => {
                    *self
                        .camera_feed
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
                    return Err(error);
                }
            }
        }
        let mask = if config.shape == CameraShape::Circle {
            VisualMask::Circle
        } else {
            VisualMask::None
        };
        let at_ticks = self.elapsed_ticks();
        let mut timeline =
            CameraLayoutTimeline::new(self.source_size, self.capture_bounds, mask, composition);
        if at_ticks > 0 {
            timeline.set_enabled(0, false);
            timeline.set_enabled(at_ticks, true);
        }
        self.camera_mask = mask;
        self.camera_composition = Some(composition);
        self.camera_layout_timeline = Some(timeline);
        self.camera_enabled.store(true, Ordering::Release);
        Ok(())
    }

    pub fn update_external_camera_layout(
        &mut self,
        shape: CameraShape,
        pip_width: u32,
        desktop_position: (i32, i32),
    ) -> bool {
        let (x, y, width, _) = crate::camera_composition::external_camera_layout(
            pip_width,
            CameraPlacement::Absolute {
                x: desktop_position.0.saturating_sub(self.capture_bounds.x),
                y: desktop_position.1.saturating_sub(self.capture_bounds.y),
            },
            shape,
            self.source_size,
            self.capture_bounds,
        );
        {
            let mut feed = self
                .camera_feed
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(feed) = feed.as_mut() else {
                return false;
            };
            feed.placement = CameraPlacement::Absolute {
                x: x as i32,
                y: y as i32,
            };
            feed.pip_width = Some(width);
            feed.shape = shape;
        }
        let at_ticks = self.clock.elapsed().as_micros().min(u128::from(u64::MAX)) as u64;
        if let Some(timeline) = self.camera_layout_timeline.as_mut() {
            timeline.update_sampled(at_ticks, self.fps, shape, pip_width, desktop_position);
        }
        true
    }

    fn elapsed_ticks(&self) -> u64 {
        self.clock.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
    }
}
