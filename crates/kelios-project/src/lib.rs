//! Platform-neutral project and timeline schema shared by the recorder and editor.
//!
//! Timeline positions use integer microsecond ticks. Integer time keeps saved
//! projects deterministic and avoids accumulating floating-point drift while
//! clips from independent capture pipelines are synchronized.

use std::{
    collections::HashSet,
    io::{Read, Seek, SeekFrom},
};

use serde::{Deserialize, Serialize};

pub const CURRENT_SCHEMA_VERSION: u32 = 7;
pub const TIMELINE_TICKS_PER_SECOND: u32 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub schema_version: u32,
    pub project_id: String,
    pub timebase: Timebase,
    pub duration_ticks: u64,
    pub frame_rate: FrameRate,
    pub assets: Vec<ProjectAsset>,
    pub tracks: Vec<ProjectTrack>,
    /// Privacy-safe pointer activity captured alongside the untouched source.
    /// Coordinates are normalized to the recorded surface (0..=10_000).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactions: Vec<InteractionEvent>,
    /// Generated, non-destructive camera motion. Missing means no Auto-Zoom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_zoom: Option<AutoZoomPlan>,
    /// Cursor and click feedback are reconstructed after screen transforms so
    /// vector edges remain sharp at every zoom level.
    #[serde(default)]
    pub pointer_overlay: bool,
    /// Compatibility marker for early Auto-Zoom recordings where the cursor
    /// was accidentally written into the otherwise clean screen track.
    #[serde(default)]
    pub baked_cursor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timebase {
    pub ticks_per_second: u32,
}

impl Default for Timebase {
    fn default() -> Self {
        Self {
            ticks_per_second: TIMELINE_TICKS_PER_SECOND,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAsset {
    pub id: String,
    pub kind: AssetKind,
    /// Portable path relative to the project directory, always using `/`.
    pub relative_path: String,
    pub duration_ticks: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform: Option<AudioWaveform>,
}

/// Bounded, channel-combined min/max peaks used to draw an audio asset
/// without decoding it on every editor frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioWaveform {
    pub points_per_second: u32,
    pub peaks: Vec<WaveformPeak>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaveformPeak(pub i16, pub i16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Video,
    Audio,
    Captions,
    Image,
    Annotations,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTrack {
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    #[serde(default)]
    pub muted: bool,
    pub clips: Vec<TimelineClip>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Screen,
    Camera,
    Microphone,
    SystemAudio,
    Captions,
    SoundEffects,
    Stickers,
    GeneratedVoice,
    Annotations,
}

impl TrackKind {
    pub const fn stable_name(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::SystemAudio => "system_audio",
            Self::Captions => "captions",
            Self::SoundEffects => "sound_effects",
            Self::Stickers => "stickers",
            Self::GeneratedVoice => "generated_voice",
            Self::Annotations => "annotations",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Screen => "Screen",
            Self::Camera => "Camera",
            Self::Microphone => "Microphone",
            Self::SystemAudio => "System audio",
            Self::Captions => "Captions",
            Self::SoundEffects => "Sound effects",
            Self::Stickers => "Stickers",
            Self::GeneratedVoice => "Generated voice",
            Self::Annotations => "Annotations",
        }
    }

    pub const fn asset_kind(self) -> AssetKind {
        match self {
            Self::Screen | Self::Camera => AssetKind::Video,
            Self::Microphone | Self::SystemAudio | Self::SoundEffects | Self::GeneratedVoice => {
                AssetKind::Audio
            }
            Self::Captions => AssetKind::Captions,
            Self::Stickers => AssetKind::Image,
            Self::Annotations => AssetKind::Annotations,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineClip {
    pub id: String,
    pub asset_id: String,
    pub timeline_start_ticks: u64,
    pub source_start_ticks: u64,
    pub duration_ticks: u64,
    #[serde(default)]
    pub visual: VisualAdjustment,
    #[serde(default)]
    pub audio: AudioAdjustment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisualAdjustment {
    /// Crop inset in basis points of the source width or height.
    pub crop_left: u16,
    pub crop_top: u16,
    pub crop_right: u16,
    pub crop_bottom: u16,
    /// Position relative to the output canvas in thousandths of its size.
    pub position_x_milli: i32,
    pub position_y_milli: i32,
    /// Scale and opacity where 1000 represents 100%.
    pub scale_milli: u16,
    pub opacity_milli: u16,
    /// Non-destructive mask applied while compositing this visual clip.
    #[serde(default)]
    pub mask: VisualMask,
    /// Optional placement inside the uncropped output frame. This preserves
    /// the live camera bubble composition for separate-media projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition: Option<CompositionRect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompositionRect {
    /// Rectangle coordinates in thousandths of the output width or height.
    pub x_milli: u16,
    pub y_milli: u16,
    pub width_milli: u16,
    pub height_milli: u16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisualMask {
    #[default]
    None,
    Circle,
}

impl Default for VisualAdjustment {
    fn default() -> Self {
        Self {
            crop_left: 0,
            crop_top: 0,
            crop_right: 0,
            crop_bottom: 0,
            position_x_milli: 0,
            position_y_milli: 0,
            scale_milli: 1_000,
            opacity_milli: 1_000,
            mask: VisualMask::None,
            composition: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioAdjustment {
    /// Linear gain where 1000 represents unity gain.
    pub gain_milli: u16,
    pub muted: bool,
}

impl Default for AudioAdjustment {
    fn default() -> Self {
        Self {
            gain_milli: 1_000,
            muted: false,
        }
    }
}

/// Serializable, deterministic operations shared by the manual editor and
/// future AI edit planner. All operations preserve the original assets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EditOperation {
    TrimStart {
        clip_id: String,
        delta_ticks: i64,
    },
    TrimEnd {
        clip_id: String,
        delta_ticks: i64,
    },
    Split {
        clip_id: String,
        timeline_ticks: u64,
    },
    Move {
        clip_id: String,
        delta_ticks: i64,
    },
    DeleteClip {
        clip_id: String,
    },
    StitchTrack {
        track_id: String,
    },
    SetCrop {
        clip_id: String,
        left: u16,
        top: u16,
        right: u16,
        bottom: u16,
    },
    SetVisual {
        clip_id: String,
        position_x_milli: i32,
        position_y_milli: i32,
        scale_milli: u16,
        opacity_milli: u16,
    },
    SetAudio {
        clip_id: String,
        gain_milli: u16,
        muted: bool,
    },
    SetTrackMuted {
        track_id: String,
        muted: bool,
    },
}

impl ProjectManifest {
    pub fn new(project_id: impl Into<String>, duration_seconds: f64, fps: u32) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            project_id: project_id.into(),
            timebase: Timebase::default(),
            duration_ticks: seconds_to_ticks(duration_seconds),
            frame_rate: FrameRate {
                numerator: fps,
                denominator: 1,
            },
            assets: Vec::new(),
            tracks: Vec::new(),
            interactions: Vec::new(),
            auto_zoom: None,
            pointer_overlay: false,
            baked_cursor: false,
        }
    }

    /// Adds an initial full-length recording track at timeline zero.
    pub fn add_recording_track(&mut self, kind: TrackKind, relative_path: impl Into<String>) {
        let stable_name = kind.stable_name();
        let asset_id = format!("asset-{stable_name}");
        let track_id = format!("track-{stable_name}");
        let clip_id = format!("clip-{stable_name}");
        self.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: kind.asset_kind(),
            relative_path: relative_path.into(),
            duration_ticks: self.duration_ticks,
            waveform: None,
        });
        self.tracks.push(ProjectTrack {
            id: track_id,
            kind,
            name: kind.display_name().to_owned(),
            muted: false,
            clips: vec![TimelineClip {
                id: clip_id,
                asset_id,
                timeline_start_ticks: 0,
                source_start_ticks: 0,
                duration_ticks: self.duration_ticks,
                visual: VisualAdjustment::default(),
                audio: AudioAdjustment::default(),
            }],
        });
    }

    /// Adds the audio stream embedded in a combined screen recording. The
    /// audio asset deliberately points at the same container as the screen
    /// asset; its distinct asset type lets the editor expose an audio lane
    /// without pretending the user recorded a separate stem.
    pub fn add_embedded_audio_track(
        &mut self,
        relative_path: impl Into<String>,
        waveform: Option<AudioWaveform>,
    ) {
        let kind = TrackKind::SystemAudio;
        let stable_name = "embedded_audio";
        let asset_id = format!("asset-{stable_name}");
        self.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: AssetKind::Audio,
            relative_path: relative_path.into(),
            duration_ticks: self.duration_ticks,
            waveform,
        });
        self.tracks.push(ProjectTrack {
            id: format!("track-{stable_name}"),
            kind,
            name: String::from("Mixed audio"),
            muted: false,
            clips: vec![TimelineClip {
                id: format!("clip-{stable_name}"),
                asset_id,
                timeline_start_ticks: 0,
                source_start_ticks: 0,
                duration_ticks: self.duration_ticks,
                visual: VisualAdjustment::default(),
                audio: AudioAdjustment::default(),
            }],
        });
    }

    pub fn duration_seconds(&self) -> f64 {
        self.duration_ticks as f64 / self.timebase.ticks_per_second as f64
    }

    pub fn set_track_waveform(&mut self, kind: TrackKind, waveform: AudioWaveform) {
        let asset_id = format!("asset-{}", kind.stable_name());
        if let Some(asset) = self.assets.iter_mut().find(|asset| asset.id == asset_id) {
            asset.waveform = Some(waveform);
        }
    }

    /// Preserves how the live camera bubble was framed when its clean camera
    /// stream is stored as a separate editor track.
    pub fn set_camera_mask(&mut self, mask: VisualMask) {
        if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
        {
            for clip in &mut track.clips {
                clip.visual.mask = mask;
            }
        }
    }

    pub fn set_camera_composition(&mut self, composition: Option<CompositionRect>) {
        if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
        {
            for clip in &mut track.clips {
                clip.visual.composition = composition;
            }
        }
    }
}

mod annotations;
mod auto_zoom;
mod decode;
mod edits;
mod validation;
mod waveform;

pub use annotations::*;
pub use auto_zoom::*;
pub use decode::*;
pub use edits::ProjectEditError;
pub use validation::ProjectValidationError;
pub use waveform::*;

#[cfg(test)]
mod tests;
