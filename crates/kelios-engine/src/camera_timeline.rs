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
                x: desktop_position.0 - self.bounds.x,
                y: desktop_position.1 - self.bounds.y,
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
