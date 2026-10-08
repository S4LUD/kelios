use super::*;
use crate::camera_composition::external_camera_layout;
use kelios_project::CompositionRect;

#[derive(Clone, Copy, PartialEq, Eq)]
struct CameraLayoutKeyframe {
    at_ticks: u64,
    enabled: bool,
    mask: VisualMask,
    composition: CompositionRect,
}

pub(super) struct CameraLayoutTimeline {
    source: (u32, u32),
    bounds: kelios_capture::CaptureRect,
    keyframes: Vec<CameraLayoutKeyframe>,
}

impl CameraLayoutTimeline {
    pub fn new(
        source: (u32, u32),
        bounds: kelios_capture::CaptureRect,
        mask: VisualMask,
        composition: CompositionRect,
    ) -> Self {
        Self {
            source,
            bounds,
            keyframes: vec![CameraLayoutKeyframe {
                at_ticks: 0,
                enabled: true,
                mask,
                composition,
            }],
        }
    }

    pub fn update(
        &mut self,
        at_ticks: u64,
        shape: CameraShape,
        pip_width: u32,
        desktop_position: (i32, i32),
    ) {
        let (_, _, _, composition) = external_camera_layout(
            pip_width,
            CameraPlacement::Absolute {
                x: desktop_position.0.saturating_sub(self.bounds.x),
                y: desktop_position.1.saturating_sub(self.bounds.y),
            },
            shape,
            self.source,
            self.bounds,
        );
        let next = CameraLayoutKeyframe {
            at_ticks,
            enabled: self.keyframes.last().is_none_or(|state| state.enabled),
            mask: if shape == CameraShape::Circle {
                VisualMask::Circle
            } else {
                VisualMask::None
            },
            composition,
        };
        if self.keyframes.last().is_some_and(|previous| {
            previous.enabled == next.enabled
                && previous.mask == next.mask
                && previous.composition == composition
        }) {
            return;
        }
        if let Some(previous) = self
            .keyframes
            .last_mut()
            .filter(|previous| previous.at_ticks == at_ticks)
        {
            *previous = next;
        } else {
            self.keyframes.push(next);
        }
    }

    /// Native drag events can exceed the video frame rate. Keep the latest
    /// position for each frame, without moving backwards across visibility
    /// changes or creating hundreds of sub-frame camera clips per second.
    pub fn update_sampled(
        &mut self,
        at_ticks: u64,
        fps: u32,
        shape: CameraShape,
        pip_width: u32,
        desktop_position: (i32, i32),
    ) {
        let fps = u128::from(fps.max(1));
        let frame = u128::from(at_ticks) * fps / 1_000_000;
        let sampled = (frame * 1_000_000 / fps) as u64;
        let sampled = sampled.max(self.keyframes.last().map_or(0, |state| state.at_ticks));
        self.update(sampled, shape, pip_width, desktop_position);
    }

    pub fn set_enabled(&mut self, at_ticks: u64, enabled: bool) {
        let Some(previous) = self.keyframes.last().copied() else {
            return;
        };
        if previous.enabled == enabled {
            return;
        }
        let next = CameraLayoutKeyframe {
            at_ticks,
            enabled,
            ..previous
        };
        if self
            .keyframes
            .last()
            .is_some_and(|state| state.at_ticks == at_ticks)
        {
            *self.keyframes.last_mut().unwrap() = next;
        } else {
            self.keyframes.push(next);
        }
    }

    pub fn apply(&self, project: &mut ProjectManifest) {
        let Some(track) = project
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
        else {
            return;
        };
        let Some(base) = track.clips.first().cloned() else {
            return;
        };
        let timeline_end = base
            .timeline_start_ticks
            .saturating_add(base.duration_ticks);
        track.clips = self
            .keyframes
            .iter()
            .enumerate()
            .filter_map(|(index, state)| {
                let start = state
                    .at_ticks
                    .max(base.timeline_start_ticks)
                    .min(timeline_end);
                let end = self
                    .keyframes
                    .get(index + 1)
                    .map(|next| next.at_ticks)
                    .unwrap_or(timeline_end)
                    .min(timeline_end);
                (state.enabled && end > start).then(|| {
                    let mut clip = base.clone();
                    clip.id = format!("{}-layout-{index}", base.id);
                    clip.timeline_start_ticks = start;
                    clip.source_start_ticks = base
                        .source_start_ticks
                        .saturating_add(start.saturating_sub(base.timeline_start_ticks));
                    clip.duration_ticks = end - start;
                    clip.visual.mask = state.mask;
                    clip.visual.composition = Some(state.composition);
                    clip
                })
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_records_the_latest_position_per_frame_in_capture_coordinates() {
        let bounds = kelios_capture::CaptureRect {
            x: -1920,
            y: 100,
            width: 1920,
            height: 1080,
        };
        let initial = CompositionRect {
            x_milli: 0,
            y_milli: 0,
            width_milli: 125,
            height_milli: 222,
        };
        let mut timeline =
            CameraLayoutTimeline::new((1920, 1080), bounds, VisualMask::Circle, initial);
        timeline.update_sampled(100_000, 30, CameraShape::Circle, 240, (-1700, 200));
        timeline.update_sampled(110_000, 30, CameraShape::Circle, 240, (-1500, 300));
        timeline.update_sampled(140_000, 30, CameraShape::Circle, 240, (-1200, 400));
        // Duplicate native move events must not create additional clips.
        timeline.update_sampled(200_000, 30, CameraShape::Circle, 240, (-1200, 400));
        assert_eq!(timeline.keyframes.len(), 3);
        assert_eq!(timeline.keyframes[1].composition.x_milli, 219);
        assert_eq!(timeline.keyframes[2].composition.x_milli, 375);
        let mut project = ProjectManifest::new("drag-test", 1.0, 30);
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        timeline.apply(&mut project);
        let clips = &project.tracks[0].clips;
        assert_eq!(clips.len(), 3);
        for pair in clips.windows(2) {
            assert_eq!(
                pair[0].timeline_start_ticks + pair[0].duration_ticks,
                pair[1].timeline_start_ticks
            );
            assert_eq!(pair[1].source_start_ticks, pair[1].timeline_start_ticks);
        }
        project.validate().unwrap();
    }

    #[test]
    fn dragging_while_disabled_or_paused_does_not_create_visible_camera_frames() {
        let bounds = kelios_capture::CaptureRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let initial = CompositionRect {
            x_milli: 0,
            y_milli: 0,
            width_milli: 125,
            height_milli: 222,
        };
        let mut timeline =
            CameraLayoutTimeline::new((1920, 1080), bounds, VisualMask::Circle, initial);
        timeline.set_enabled(115_000, false);
        timeline.update_sampled(120_000, 30, CameraShape::Circle, 240, (700, 300));
        // The media clock is frozen while paused. Repeated changes at the same
        // timestamp replace the layout rather than adding time to the video.
        timeline.update_sampled(120_000, 30, CameraShape::Circle, 240, (800, 400));
        assert_eq!(timeline.keyframes.len(), 2);
        assert_eq!(timeline.keyframes[1].at_ticks, 115_000);
        assert!(!timeline.keyframes[1].enabled);
        timeline.set_enabled(250_000, true);
        let mut project = ProjectManifest::new("paused-drag", 1.0, 30);
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        timeline.apply(&mut project);
        assert_eq!(project.tracks[0].clips[1].timeline_start_ticks, 250_000);
        assert_eq!(
            project.tracks[0].clips[1]
                .visual
                .composition
                .unwrap()
                .x_milli,
            417
        );
        project.validate().unwrap();
    }

    #[test]
    fn circle_landscape_and_portrait_changes_keep_their_dimensions_and_masks() {
        let bounds = kelios_capture::CaptureRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let initial = CompositionRect {
            x_milli: 0,
            y_milli: 0,
            width_milli: 125,
            height_milli: 222,
        };
        let mut timeline =
            CameraLayoutTimeline::new((1920, 1080), bounds, VisualMask::Circle, initial);
        timeline.update_sampled(300_000, 30, CameraShape::Rectangle, 320, (500, 100));
        timeline.update_sampled(600_000, 30, CameraShape::Portrait, 180, (900, 300));
        let mut project = ProjectManifest::new("shape-changes", 1.0, 30);
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        timeline.apply(&mut project);
        let clips = &project.tracks[0].clips;
        assert_eq!(clips.len(), 3);
        assert_eq!(clips[0].visual.mask, VisualMask::Circle);
        assert_eq!(clips[1].visual.mask, VisualMask::None);
        assert_eq!(clips[2].visual.mask, VisualMask::None);
        let landscape = clips[1].visual.composition.unwrap();
        let portrait = clips[2].visual.composition.unwrap();
        assert!(u32::from(landscape.width_milli) * 1920 > u32::from(landscape.height_milli) * 1080);
        assert!(u32::from(portrait.width_milli) * 1920 < u32::from(portrait.height_milli) * 1080);
        assert_ne!(landscape.x_milli, portrait.x_milli);
        project.validate().unwrap();
    }

    #[test]
    fn shape_change_replaces_the_previous_layout_without_overlap() {
        let bounds = kelios_capture::CaptureRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let initial = CompositionRect {
            x_milli: 800,
            y_milli: 644,
            width_milli: 125,
            height_milli: 222,
        };
        let mut timeline =
            CameraLayoutTimeline::new((1920, 1080), bounds, VisualMask::Circle, initial);
        timeline.update(750_000, CameraShape::Rectangle, 320, (1500, 760));
        let mut project = ProjectManifest::new("layout-test", 2.0, 30);
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        project.set_camera_mask(VisualMask::Circle);
        project.set_camera_composition(Some(initial));

        timeline.apply(&mut project);

        let clips = &project.tracks[0].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].duration_ticks, 750_000);
        assert_eq!(clips[1].timeline_start_ticks, 750_000);
        assert_eq!(clips[0].visual.mask, VisualMask::Circle);
        assert_eq!(clips[1].visual.mask, VisualMask::None);
        assert_eq!(clips[0].duration_ticks + clips[1].duration_ticks, 2_000_000);
        project.validate().unwrap();
    }

    #[test]
    fn disabled_camera_creates_a_real_timeline_gap() {
        let bounds = kelios_capture::CaptureRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let composition = CompositionRect {
            x_milli: 800,
            y_milli: 644,
            width_milli: 125,
            height_milli: 222,
        };
        let mut timeline =
            CameraLayoutTimeline::new((1920, 1080), bounds, VisualMask::Circle, composition);
        timeline.set_enabled(500_000, false);
        timeline.set_enabled(1_250_000, true);
        let mut project = ProjectManifest::new("visibility-test", 2.0, 30);
        project.add_recording_track(TrackKind::Camera, "camera.mp4");

        timeline.apply(&mut project);

        let clips = &project.tracks[0].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].timeline_start_ticks, 0);
        assert_eq!(clips[0].duration_ticks, 500_000);
        assert_eq!(clips[1].timeline_start_ticks, 1_250_000);
        assert_eq!(clips[1].source_start_ticks, 1_250_000);
        project.validate().unwrap();
    }
}
