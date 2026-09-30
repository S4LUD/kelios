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

pub const CURRENT_SCHEMA_VERSION: u32 = 12;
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
    /// The clean screen asset whose source clock owns recording-time metadata
    /// such as pointer events, Auto-Zoom, annotations, camera, and audio
    /// sidecars. Imported media never inherits these effects merely because it
    /// occupies the same project timeline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_source_asset_id: Option<String>,
    /// Timed, editable source transcripts. Transcript text remains separate
    /// from caption presentation so corrections and timeline edits share one
    /// source of truth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transcripts: Vec<TranscriptTrack>,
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
    /// User-facing filename retained independently from the portable path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// True when this image belongs to the Elements library rather than the
    /// general Media library. Asset kind alone cannot express that distinction.
    #[serde(default)]
    pub is_element: bool,
    /// Generated shape rasters back timeline elements but are not reusable
    /// library entries alongside images explicitly imported by the user.
    #[serde(default)]
    pub generated: bool,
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
    Media,
    Camera,
    Audio,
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
            Self::Media => "media",
            Self::Camera => "camera",
            Self::Audio => "audio",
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
            Self::Media => "Media",
            Self::Camera => "Camera",
            Self::Audio => "Audio",
            Self::Microphone => "Microphone",
            Self::SystemAudio => "System audio",
            Self::Captions => "Captions",
            Self::SoundEffects => "Sound effects",
            Self::Stickers => "Elements",
            Self::GeneratedVoice => "Generated voice",
            Self::Annotations => "Annotations",
        }
    }

    pub const fn asset_kind(self) -> AssetKind {
        match self {
            Self::Screen | Self::Media | Self::Camera => AssetKind::Video,
            Self::Audio
            | Self::Microphone
            | Self::SystemAudio
            | Self::SoundEffects
            | Self::GeneratedVoice => AssetKind::Audio,
            Self::Captions => AssetKind::Captions,
            Self::Stickers => AssetKind::Image,
            Self::Annotations => AssetKind::Annotations,
        }
    }

    pub const fn supports_asset_kind(self, kind: AssetKind) -> bool {
        match self {
            Self::Screen | Self::Media => matches!(kind, AssetKind::Video | AssetKind::Image),
            _ => self.asset_kind() as u8 == kind as u8,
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
    /// Optional effect applied at the boundary between this screen clip and
    /// the next screen clip. Cut is represented by `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<ClipTransition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingSourceTime {
    pub timeline_start_ticks: u64,
    pub timeline_end_ticks: u64,
    pub source_start_ticks: u64,
    pub source_ticks: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptTrack {
    pub id: String,
    pub language: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_track_id: Option<String>,
    pub segments: Vec<TranscriptSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub id: String,
    pub start_ticks: u64,
    pub end_ticks: u64,
    pub words: Vec<TranscriptWord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranscriptWord {
    pub id: String,
    pub text: String,
    pub start_ticks: u64,
    pub end_ticks: u64,
}

impl TranscriptSegment {
    pub fn text(&self) -> String {
        self.words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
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
    /// Clockwise rotation in thousandths of a degree.
    #[serde(default)]
    pub rotation_milli_degrees: i32,
    #[serde(default)]
    pub entrance_animation: ElementAnimation,
    #[serde(default)]
    pub exit_animation: ElementAnimation,
    #[serde(default)]
    pub animation_duration_ticks: u64,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ElementAnimation {
    #[default]
    None,
    Fade,
    Scale,
    SlideUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipTransition {
    pub kind: TransitionKind,
    pub duration_ticks: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionKind {
    Fade,
    DipToBlack,
    SlideLeft,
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
            rotation_milli_degrees: 0,
            entrance_animation: ElementAnimation::None,
            exit_animation: ElementAnimation::None,
            animation_duration_ticks: 300_000,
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
    /// Non-destructive fades measured in project timeline ticks.
    #[serde(default)]
    pub fade_in_ticks: u64,
    #[serde(default)]
    pub fade_out_ticks: u64,
}

impl Default for AudioAdjustment {
    fn default() -> Self {
        Self {
            gain_milli: 1_000,
            muted: false,
            fade_in_ticks: 0,
            fade_out_ticks: 0,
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
    SetAudioFades {
        clip_id: String,
        fade_in_ticks: u64,
        fade_out_ticks: u64,
    },
    AddAssetToTimeline {
        asset_id: String,
        timeline_start_ticks: u64,
        #[serde(default)]
        as_element: bool,
    },
    AppendAssetToVideoTrack {
        asset_id: String,
    },
    SetElementVisual {
        clip_id: String,
        position_x_milli: i32,
        position_y_milli: i32,
        scale_milli: u16,
        opacity_milli: u16,
        rotation_milli_degrees: i32,
        entrance_animation: ElementAnimation,
        exit_animation: ElementAnimation,
        animation_duration_ticks: u64,
    },
    SetTransition {
        clip_id: String,
        transition: Option<ClipTransition>,
    },
    SetTrackMuted {
        track_id: String,
        muted: bool,
    },
    SetTranscriptSegmentText {
        transcript_id: String,
        segment_id: String,
        text: String,
    },
    SetTranscriptWordText {
        transcript_id: String,
        word_id: String,
        text: String,
    },
    DeleteTranscriptWords {
        transcript_id: String,
        word_ids: Vec<String>,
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
            recording_source_asset_id: None,
            transcripts: Vec::new(),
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
        if kind == TrackKind::Screen && self.recording_source_asset_id.is_none() {
            self.recording_source_asset_id = Some(asset_id.clone());
        }
        self.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: kind.asset_kind(),
            display_name: None,
            is_element: false,
            generated: false,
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
                transition_out: None,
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
            display_name: None,
            is_element: false,
            generated: false,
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
                transition_out: None,
            }],
        });
    }

    pub fn duration_seconds(&self) -> f64 {
        self.duration_ticks as f64 / self.timebase.ticks_per_second as f64
    }

    /// Resolves project time through the active original-screen clip. A
    /// missing result intentionally means that imported primary media is
    /// active and recording-only overlays must be hidden.
    pub fn recording_source_time_at(&self, timeline_ticks: u64) -> Option<RecordingSourceTime> {
        let owner = self.recording_source_asset_id.as_deref()?;
        let clip = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)?
            .clips
            .iter()
            .find(|clip| {
                clip.asset_id == owner
                    && timeline_ticks >= clip.timeline_start_ticks
                    && timeline_ticks
                        < clip
                            .timeline_start_ticks
                            .saturating_add(clip.duration_ticks)
            })?;
        let timeline_end_ticks = clip
            .timeline_start_ticks
            .saturating_add(clip.duration_ticks);
        Some(RecordingSourceTime {
            timeline_start_ticks: clip.timeline_start_ticks,
            timeline_end_ticks,
            source_start_ticks: clip.source_start_ticks,
            source_ticks: clip
                .source_start_ticks
                .saturating_add(timeline_ticks - clip.timeline_start_ticks),
        })
    }

    /// Projects immutable source interaction metadata into the edited
    /// timeline. Splits and reordered source ranges therefore preserve cursor
    /// and click timing without mutating the captured data.
    pub fn timeline_recording_interactions(&self) -> Vec<InteractionEvent> {
        let Some(owner) = self.recording_source_asset_id.as_deref() else {
            return Vec::new();
        };
        let Some(screen) = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
        else {
            return Vec::new();
        };
        let mut projected = Vec::new();
        for clip in screen.clips.iter().filter(|clip| clip.asset_id == owner) {
            let source_end = clip.source_start_ticks.saturating_add(clip.duration_ticks);
            let timeline_end = clip
                .timeline_start_ticks
                .saturating_add(clip.duration_ticks);
            if let Some(cursor) =
                interpolated_cursor_at(&self.interactions, clip.source_start_ticks)
            {
                projected.push(InteractionEvent {
                    at_ticks: clip.timeline_start_ticks,
                    kind: InteractionKind::CursorMove,
                    x: (cursor.x * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    y: (cursor.y * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    cursor: cursor.cursor,
                });
            }
            projected.extend(
                self.interactions
                    .iter()
                    .filter(|event| {
                        event.at_ticks >= clip.source_start_ticks && event.at_ticks < source_end
                    })
                    .map(|event| InteractionEvent {
                        at_ticks: clip
                            .timeline_start_ticks
                            .saturating_add(event.at_ticks - clip.source_start_ticks),
                        ..*event
                    }),
            );
            if clip.duration_ticks > 1
                && let Some(cursor) =
                    interpolated_cursor_at(&self.interactions, source_end.saturating_sub(1))
            {
                projected.push(InteractionEvent {
                    at_ticks: timeline_end.saturating_sub(1),
                    kind: InteractionKind::CursorMove,
                    x: (cursor.x * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    y: (cursor.y * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    cursor: cursor.cursor,
                });
            }
        }
        projected.sort_by_key(|event| event.at_ticks);
        projected.dedup();
        projected
    }

    pub fn timeline_recording_ranges(&self) -> Vec<(u64, u64)> {
        let Some(owner) = self.recording_source_asset_id.as_deref() else {
            return Vec::new();
        };
        self.tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
            .into_iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| clip.asset_id == owner)
            .map(|clip| {
                (
                    clip.timeline_start_ticks,
                    clip.timeline_start_ticks
                        .saturating_add(clip.duration_ticks),
                )
            })
            .collect()
    }

    pub fn timeline_auto_zoom(&self) -> Option<AutoZoomPlan> {
        let settings = self.auto_zoom.as_ref()?.settings;
        AutoZoomPlan::generate(
            settings,
            &self.timeline_recording_interactions(),
            self.duration_ticks,
        )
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
