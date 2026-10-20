use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReelsLayout {
    #[default]
    Standard,
    CameraTop,
    CameraBottom,
}

impl ReelsLayout {
    pub fn is_standard(&self) -> bool {
        *self == Self::Standard
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReelsRegions {
    pub main: CompositionRect,
    pub camera: Option<CompositionRect>,
}

impl OutputCanvas {
    pub fn reels_enabled(self) -> bool {
        self.aspect == OutputAspect::Portrait && !self.reels.is_standard()
    }

    /// Rendering override only: Standard restores the saved framing/background.
    pub fn effective(mut self) -> Self {
        if self.reels_enabled() {
            self.reels = ReelsLayout::Standard;
            self.padding_percent = 0;
            self.framing = CanvasFraming {
                fit: CanvasFit::Fill,
                ..Default::default()
            };
            self.ambient.mode = CanvasBackgroundMode::Color;
        }
        self
    }

    pub fn reels_regions(self, camera: bool) -> ReelsRegions {
        let rect = |y, height| CompositionRect {
            x_milli: 0,
            y_milli: y,
            width_milli: 1000,
            height_milli: height,
        };
        if !self.reels_enabled() || !camera {
            return ReelsRegions {
                main: rect(0, 1000),
                camera: None,
            };
        }
        let camera_y = if self.reels == ReelsLayout::CameraTop {
            0
        } else {
            500
        };
        ReelsRegions {
            main: rect(500 - camera_y, 500),
            camera: Some(rect(camera_y, 500)),
        }
    }
}

impl ProjectManifest {
    /// The same visible camera segments drive preview and export fallback.
    pub fn reels_camera_clips(&self) -> impl Iterator<Item = &TimelineClip> {
        self.tracks
            .iter()
            .find(|t| t.kind == TrackKind::Camera && !t.muted)
            .into_iter()
            .flat_map(|t| t.clips.iter())
            .filter(|clip| {
                clip.visual.opacity_milli > 0
                    && self
                        .assets
                        .iter()
                        .any(|a| a.id == clip.asset_id && a.kind == AssetKind::Video)
            })
    }
    pub fn reels_camera_at(&self, ticks: u64) -> Option<&TimelineClip> {
        self.reels_camera_clips().find(|clip| {
            ticks >= clip.timeline_start_ticks
                && ticks
                    < clip
                        .timeline_start_ticks
                        .saturating_add(clip.duration_ticks)
        })
    }
}

#[cfg(test)]
#[path = "reels_tests.rs"]
mod tests;
