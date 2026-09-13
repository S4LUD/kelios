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

pub const CURRENT_SCHEMA_VERSION: u32 = 4;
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

    /// Applies one non-destructive edit transactionally. The manifest is only
    /// replaced after the complete result passes project validation.
    pub fn apply_edit(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        let mut edited = self.clone();
        edited.apply_edit_unchecked(operation)?;
        edited.validate().map_err(ProjectEditError::InvalidResult)?;
        *self = edited;
        Ok(())
    }

    fn apply_edit_unchecked(&mut self, operation: EditOperation) -> Result<(), ProjectEditError> {
        match operation {
            EditOperation::TrimStart {
                clip_id,
                delta_ticks,
            } => {
                let clip = self.clip_mut(&clip_id)?;
                clip.timeline_start_ticks = add_signed(clip.timeline_start_ticks, delta_ticks)?;
                clip.source_start_ticks = add_signed(clip.source_start_ticks, delta_ticks)?;
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
            }
            EditOperation::TrimEnd {
                clip_id,
                delta_ticks,
            } => {
                let clip = self.clip_mut(&clip_id)?;
                clip.duration_ticks = subtract_signed(clip.duration_ticks, delta_ticks)?;
            }
            EditOperation::Move {
                clip_id,
                delta_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let original_start =
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks;
                let target_start = add_signed(original_start, delta_ticks)?;
                let asset_id = self.tracks[track_index].clips[clip_index].asset_id.clone();
                let ripple = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .is_some_and(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image));
                if ripple {
                    let moved = self.tracks[track_index].clips.remove(clip_index);
                    self.tracks[track_index]
                        .clips
                        .sort_by_key(|clip| clip.timeline_start_ticks);
                    let insert_at = self.tracks[track_index]
                        .clips
                        .iter()
                        .position(|clip| {
                            target_start
                                < clip
                                    .timeline_start_ticks
                                    .saturating_add(clip.duration_ticks / 2)
                        })
                        .unwrap_or(self.tracks[track_index].clips.len());
                    self.tracks[track_index].clips.insert(insert_at, moved);
                    pack_track_clips(&mut self.tracks[track_index].clips)?;
                } else {
                    self.tracks[track_index].clips[clip_index].timeline_start_ticks = target_start;
                }
            }
            EditOperation::DeleteClip { clip_id } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let asset_id = self.tracks[track_index].clips[clip_index].asset_id.clone();
                let ripple = self
                    .assets
                    .iter()
                    .find(|asset| asset.id == asset_id)
                    .is_some_and(|asset| matches!(asset.kind, AssetKind::Video | AssetKind::Image));
                self.tracks[track_index].clips.remove(clip_index);
                if ripple {
                    pack_track_clips(&mut self.tracks[track_index].clips)?;
                }
            }
            EditOperation::Split {
                clip_id,
                timeline_ticks,
            } => {
                let (track_index, clip_index) = self.clip_position(&clip_id)?;
                let original = self.tracks[track_index].clips[clip_index].clone();
                let end = original
                    .timeline_start_ticks
                    .checked_add(original.duration_ticks)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                if timeline_ticks <= original.timeline_start_ticks || timeline_ticks >= end {
                    return Err(ProjectEditError::SplitOutsideClip);
                }
                let left_duration = timeline_ticks - original.timeline_start_ticks;
                let right_duration = original.duration_ticks - left_duration;
                let mut right = original.clone();
                right.id = self.unique_split_id(&original.id);
                right.timeline_start_ticks = timeline_ticks;
                right.source_start_ticks = original
                    .source_start_ticks
                    .checked_add(left_duration)
                    .ok_or(ProjectEditError::ArithmeticOverflow)?;
                right.duration_ticks = right_duration;
                self.tracks[track_index].clips[clip_index].duration_ticks = left_duration;
                self.tracks[track_index].clips.insert(clip_index + 1, right);
            }
            EditOperation::StitchTrack { track_id } => {
                let track = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                track.clips.sort_by_key(|clip| clip.timeline_start_ticks);
                pack_track_clips(&mut track.clips)?;
            }
            EditOperation::SetCrop {
                clip_id,
                left,
                top,
                right,
                bottom,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.crop_left = left;
                visual.crop_top = top;
                visual.crop_right = right;
                visual.crop_bottom = bottom;
            }
            EditOperation::SetVisual {
                clip_id,
                position_x_milli,
                position_y_milli,
                scale_milli,
                opacity_milli,
            } => {
                if !matches!(
                    self.clip_asset_kind(&clip_id)?,
                    AssetKind::Video | AssetKind::Image
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let visual = &mut self.clip_mut(&clip_id)?.visual;
                visual.position_x_milli = position_x_milli;
                visual.position_y_milli = position_y_milli;
                visual.scale_milli = scale_milli;
                visual.opacity_milli = opacity_milli;
            }
            EditOperation::SetAudio {
                clip_id,
                gain_milli,
                muted,
            } => {
                if self.clip_asset_kind(&clip_id)? != AssetKind::Audio {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                let audio = &mut self.clip_mut(&clip_id)?.audio;
                audio.gain_milli = gain_milli;
                audio.muted = muted;
            }
            EditOperation::SetTrackMuted { track_id, muted } => {
                let track = self
                    .tracks
                    .iter_mut()
                    .find(|track| track.id == track_id)
                    .ok_or(ProjectEditError::TrackNotFound)?;
                if !matches!(
                    track.kind,
                    TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    return Err(ProjectEditError::AdjustmentNotSupported);
                }
                track.muted = muted;
            }
        }
        Ok(())
    }

    fn clip_position(&self, clip_id: &str) -> Result<(usize, usize), ProjectEditError> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(track_index, track)| {
                track
                    .clips
                    .iter()
                    .position(|clip| clip.id == clip_id)
                    .map(|clip_index| (track_index, clip_index))
            })
            .ok_or(ProjectEditError::ClipNotFound)
    }

    fn clip_mut(&mut self, clip_id: &str) -> Result<&mut TimelineClip, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        Ok(&mut self.tracks[track_index].clips[clip_index])
    }

    fn clip_asset_kind(&self, clip_id: &str) -> Result<AssetKind, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        let asset_id = &self.tracks[track_index].clips[clip_index].asset_id;
        self.assets
            .iter()
            .find(|asset| asset.id == *asset_id)
            .map(|asset| asset.kind)
            .ok_or(ProjectEditError::ClipNotFound)
    }

    fn unique_split_id(&self, source_id: &str) -> String {
        (1u64..)
            .map(|sequence| format!("{source_id}-split-{sequence}"))
            .find(|candidate| {
                self.tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .all(|clip| clip.id != *candidate)
            })
            .expect("finite project cannot exhaust split IDs")
    }

    pub fn validate(&self) -> Result<(), ProjectValidationError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ProjectValidationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }
        if self.project_id.trim().is_empty() {
            return Err(ProjectValidationError::EmptyProjectId);
        }
        if self.timebase.ticks_per_second == 0 {
            return Err(ProjectValidationError::InvalidTimebase);
        }
        if self.frame_rate.numerator == 0 || self.frame_rate.denominator == 0 {
            return Err(ProjectValidationError::InvalidFrameRate);
        }

        let mut asset_ids = HashSet::new();
        for asset in &self.assets {
            if asset.id.is_empty() || !asset_ids.insert(asset.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyAssetId(
                    asset.id.clone(),
                ));
            }
            if !is_portable_relative_path(&asset.relative_path) {
                return Err(ProjectValidationError::UnsafeAssetPath(
                    asset.relative_path.clone(),
                ));
            }
            if let Some(waveform) = &asset.waveform {
                if asset.kind != AssetKind::Audio
                    || waveform.points_per_second == 0
                    || waveform.peaks.len() > MAX_WAVEFORM_POINTS
                {
                    return Err(ProjectValidationError::InvalidWaveform(asset.id.clone()));
                }
            }
        }

        let mut track_ids = HashSet::new();
        let mut clip_ids = HashSet::new();
        for track in &self.tracks {
            if track.id.is_empty() || !track_ids.insert(track.id.as_str()) {
                return Err(ProjectValidationError::DuplicateOrEmptyTrackId(
                    track.id.clone(),
                ));
            }
            for clip in &track.clips {
                if clip.id.is_empty() || !clip_ids.insert(clip.id.as_str()) {
                    return Err(ProjectValidationError::DuplicateOrEmptyClipId(
                        clip.id.clone(),
                    ));
                }
                if clip.duration_ticks == 0 {
                    return Err(ProjectValidationError::EmptyClip(clip.id.clone()));
                }
                if !asset_ids.contains(clip.asset_id.as_str()) {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                }
                let Some(timeline_end) = clip.timeline_start_ticks.checked_add(clip.duration_ticks)
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if timeline_end > self.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideTimeline(clip.id.clone()));
                }
                let Some(asset) = self.assets.iter().find(|asset| asset.id == clip.asset_id) else {
                    return Err(ProjectValidationError::MissingAsset {
                        clip_id: clip.id.clone(),
                        asset_id: clip.asset_id.clone(),
                    });
                };
                if asset.kind != track.kind.asset_kind() {
                    return Err(ProjectValidationError::TrackAssetKindMismatch {
                        track_id: track.id.clone(),
                        asset_id: asset.id.clone(),
                    });
                }
                let Some(source_end) = clip.source_start_ticks.checked_add(clip.duration_ticks)
                else {
                    return Err(ProjectValidationError::ClipTimeOverflow(clip.id.clone()));
                };
                if source_end > asset.duration_ticks {
                    return Err(ProjectValidationError::ClipOutsideAsset(clip.id.clone()));
                }
                let visual = clip.visual;
                if u32::from(visual.crop_left) + u32::from(visual.crop_right) >= 10_000
                    || u32::from(visual.crop_top) + u32::from(visual.crop_bottom) >= 10_000
                    || !(-100_000..=100_000).contains(&visual.position_x_milli)
                    || !(-100_000..=100_000).contains(&visual.position_y_milli)
                    || !(100..=10_000).contains(&visual.scale_milli)
                    || visual.opacity_milli > 1_000
                {
                    return Err(ProjectValidationError::InvalidVisualAdjustment(
                        clip.id.clone(),
                    ));
                }
                if clip.audio.gain_milli > 4_000 {
                    return Err(ProjectValidationError::InvalidAudioAdjustment(
                        clip.id.clone(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn pack_track_clips(clips: &mut [TimelineClip]) -> Result<(), ProjectEditError> {
    let mut cursor = 0u64;
    for clip in clips {
        clip.timeline_start_ticks = cursor;
        cursor = cursor
            .checked_add(clip.duration_ticks)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
    }
    Ok(())
}

fn add_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_add(delta as u64)
            .ok_or(ProjectEditError::ArithmeticOverflow)
    } else {
        value
            .checked_sub(delta.unsigned_abs())
            .ok_or(ProjectEditError::EditOutsideBounds)
    }
}

fn subtract_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_sub(delta as u64)
            .ok_or(ProjectEditError::EditOutsideBounds)
    } else {
        value
            .checked_add(delta.unsigned_abs())
            .ok_or(ProjectEditError::ArithmeticOverflow)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectEditError {
    ClipNotFound,
    TrackNotFound,
    SplitOutsideClip,
    EditOutsideBounds,
    ArithmeticOverflow,
    AdjustmentNotSupported,
    InvalidResult(ProjectValidationError),
}

impl std::fmt::Display for ProjectEditError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ClipNotFound => formatter.write_str("selected clip no longer exists"),
            Self::TrackNotFound => formatter.write_str("selected track no longer exists"),
            Self::SplitOutsideClip => formatter
                .write_str("move the playhead between the clip start and end before splitting"),
            Self::EditOutsideBounds => formatter.write_str("edit would move outside the source"),
            Self::ArithmeticOverflow => formatter.write_str("edit timing is too large"),
            Self::AdjustmentNotSupported => {
                formatter.write_str("that adjustment is not supported by this clip type")
            }
            Self::InvalidResult(error) => write!(formatter, "edit is not valid: {error}"),
        }
    }
}

impl std::error::Error for ProjectEditError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectValidationError {
    UnsupportedSchemaVersion(u32),
    EmptyProjectId,
    InvalidTimebase,
    InvalidFrameRate,
    DuplicateOrEmptyAssetId(String),
    DuplicateOrEmptyTrackId(String),
    DuplicateOrEmptyClipId(String),
    EmptyClip(String),
    UnsafeAssetPath(String),
    InvalidWaveform(String),
    MissingAsset { clip_id: String, asset_id: String },
    TrackAssetKindMismatch { track_id: String, asset_id: String },
    ClipTimeOverflow(String),
    ClipOutsideTimeline(String),
    ClipOutsideAsset(String),
    InvalidVisualAdjustment(String),
    InvalidAudioAdjustment(String),
}

impl std::fmt::Display for ProjectValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion(version) => {
                write!(formatter, "unsupported project schema version {version}")
            }
            Self::EmptyProjectId => formatter.write_str("project ID is empty"),
            Self::InvalidTimebase => formatter.write_str("timeline timebase must be non-zero"),
            Self::InvalidFrameRate => formatter.write_str("frame rate must be non-zero"),
            Self::DuplicateOrEmptyAssetId(id) => write!(formatter, "invalid asset ID `{id}`"),
            Self::DuplicateOrEmptyTrackId(id) => write!(formatter, "invalid track ID `{id}`"),
            Self::DuplicateOrEmptyClipId(id) => write!(formatter, "invalid clip ID `{id}`"),
            Self::EmptyClip(id) => write!(formatter, "clip `{id}` has no duration"),
            Self::UnsafeAssetPath(path) => write!(formatter, "unsafe asset path `{path}`"),
            Self::InvalidWaveform(id) => write!(formatter, "invalid waveform for asset `{id}`"),
            Self::MissingAsset { clip_id, asset_id } => {
                write!(
                    formatter,
                    "clip `{clip_id}` references missing asset `{asset_id}`"
                )
            }
            Self::TrackAssetKindMismatch { track_id, asset_id } => write!(
                formatter,
                "track `{track_id}` cannot contain asset `{asset_id}` of that media type"
            ),
            Self::ClipTimeOverflow(id) => write!(formatter, "clip `{id}` time range overflows"),
            Self::ClipOutsideTimeline(id) => {
                write!(formatter, "clip `{id}` extends beyond the project timeline")
            }
            Self::ClipOutsideAsset(id) => {
                write!(formatter, "clip `{id}` extends beyond its source asset")
            }
            Self::InvalidVisualAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid visual adjustments")
            }
            Self::InvalidAudioAdjustment(id) => {
                write!(formatter, "clip `{id}` has invalid audio adjustments")
            }
        }
    }
}

impl std::error::Error for ProjectValidationError {}

pub const DEFAULT_WAVEFORM_POINTS_PER_SECOND: u32 = 50;
pub const MAX_WAVEFORM_POINTS: usize = 200_000;

#[derive(Debug)]
pub enum WaveformError {
    Io(std::io::Error),
    InvalidWav(&'static str),
    UnsupportedFormat,
}

impl std::fmt::Display for WaveformError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::InvalidWav(reason) => write!(formatter, "invalid WAV file: {reason}"),
            Self::UnsupportedFormat => formatter.write_str("WAV must contain 32-bit float PCM"),
        }
    }
}

impl std::error::Error for WaveformError {}

impl From<std::io::Error> for WaveformError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Generates a bounded min/max envelope from the float WAV stems written by
/// Kelios. Input is streamed, so long recordings do not need to fit in memory.
pub fn summarize_float_wav<R: Read + Seek>(
    reader: &mut R,
    requested_points_per_second: u32,
) -> Result<AudioWaveform, WaveformError> {
    let mut riff = [0u8; 12];
    reader.read_exact(&mut riff)?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(WaveformError::InvalidWav("missing RIFF/WAVE header"));
    }

    let mut format = None;
    let (data_start, data_len) = loop {
        let mut chunk = [0u8; 8];
        reader.read_exact(&mut chunk)?;
        let chunk_size = u32::from_le_bytes(chunk[4..8].try_into().unwrap()) as u64;
        match &chunk[0..4] {
            b"fmt " => {
                if !(16..=128).contains(&chunk_size) {
                    return Err(WaveformError::InvalidWav("invalid format chunk"));
                }
                let mut bytes = vec![0u8; chunk_size as usize];
                reader.read_exact(&mut bytes)?;
                format = Some((
                    u16::from_le_bytes(bytes[0..2].try_into().unwrap()),
                    u16::from_le_bytes(bytes[2..4].try_into().unwrap()),
                    u32::from_le_bytes(bytes[4..8].try_into().unwrap()),
                    u16::from_le_bytes(bytes[12..14].try_into().unwrap()),
                    u16::from_le_bytes(bytes[14..16].try_into().unwrap()),
                ));
            }
            b"data" => break (reader.stream_position()?, chunk_size),
            _ => {
                reader.seek(SeekFrom::Current(chunk_size as i64))?;
            }
        }
        if chunk_size % 2 == 1 {
            reader.seek(SeekFrom::Current(1))?;
        }
    };

    let Some((audio_format, channels, sample_rate, block_align, bits_per_sample)) = format else {
        return Err(WaveformError::InvalidWav("missing format chunk"));
    };
    if audio_format != 3
        || channels == 0
        || sample_rate == 0
        || bits_per_sample != 32
        || block_align != channels.saturating_mul(4)
    {
        return Err(WaveformError::UnsupportedFormat);
    }

    let total_frames = data_len / block_align as u64;
    let requested_rate = requested_points_per_second.max(1);
    let base_frames_per_point = (sample_rate / requested_rate).max(1) as u64;
    let bounded_frames_per_point = total_frames
        .div_ceil(MAX_WAVEFORM_POINTS as u64)
        .max(base_frames_per_point);
    let points_per_second = (sample_rate as u64 / bounded_frames_per_point).max(1) as u32;
    let bytes_per_point = bounded_frames_per_point
        .saturating_mul(block_align as u64)
        .min(8 * 1024 * 1024) as usize;
    let mut buffer = vec![0u8; bytes_per_point.max(block_align as usize)];
    let mut remaining = data_len;
    let mut peaks = Vec::with_capacity(
        total_frames
            .div_ceil(bounded_frames_per_point)
            .min(MAX_WAVEFORM_POINTS as u64) as usize,
    );
    reader.seek(SeekFrom::Start(data_start))?;

    while remaining >= block_align as u64 && peaks.len() < MAX_WAVEFORM_POINTS {
        let wanted = remaining.min(buffer.len() as u64) as usize;
        let aligned = wanted - wanted % block_align as usize;
        reader.read_exact(&mut buffer[..aligned])?;
        remaining -= aligned as u64;
        let mut minimum = 1.0f32;
        let mut maximum = -1.0f32;
        for sample in buffer[..aligned].chunks_exact(4) {
            let value = f32::from_le_bytes(sample.try_into().unwrap());
            if value.is_finite() {
                minimum = minimum.min(value);
                maximum = maximum.max(value);
            }
        }
        if minimum > maximum {
            minimum = 0.0;
            maximum = 0.0;
        }
        peaks.push(WaveformPeak(
            (minimum.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16,
            (maximum.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16,
        ));
    }

    Ok(AudioWaveform {
        points_per_second,
        peaks,
    })
}

#[derive(Debug)]
pub enum ProjectDecodeError {
    Json(serde_json::Error),
    UnsupportedLegacyVersion(u32),
    UnknownLegacyTrackKind(String),
    Validation(ProjectValidationError),
}

impl std::fmt::Display for ProjectDecodeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(error) => write!(formatter, "invalid project JSON: {error}"),
            Self::UnsupportedLegacyVersion(version) => {
                write!(formatter, "unsupported legacy project version {version}")
            }
            Self::UnknownLegacyTrackKind(kind) => {
                write!(formatter, "unknown legacy track kind `{kind}`")
            }
            Self::Validation(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for ProjectDecodeError {}

impl From<serde_json::Error> for ProjectDecodeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<ProjectValidationError> for ProjectDecodeError {
    fn from(error: ProjectValidationError) -> Self {
        Self::Validation(error)
    }
}

#[derive(Deserialize)]
struct LegacyProjectManifest {
    version: u32,
    duration_seconds: f64,
    fps: u32,
    tracks: Vec<LegacyProjectTrack>,
}

#[derive(Deserialize)]
struct LegacyProjectTrack {
    kind: String,
    file: String,
}

/// Decodes the current schema or upgrades earlier Kelios recording manifests
/// in memory. Migration never alters the source file.
pub fn decode_manifest(
    bytes: &[u8],
    legacy_project_id: impl Into<String>,
) -> Result<ProjectManifest, ProjectDecodeError> {
    let value: serde_json::Value = serde_json::from_slice(bytes)?;
    if value.get("schema_version").is_some() {
        let mut manifest: ProjectManifest = serde_json::from_value(value)?;
        // Versions 2 and 3 use defaults for newer non-destructive clip and
        // track controls, so adopting the current schema needs no data rewrite.
        if matches!(manifest.schema_version, 2 | 3) {
            manifest.schema_version = CURRENT_SCHEMA_VERSION;
        }
        manifest.validate()?;
        return Ok(manifest);
    }

    let legacy: LegacyProjectManifest = serde_json::from_value(value)?;
    if legacy.version != 1 {
        return Err(ProjectDecodeError::UnsupportedLegacyVersion(legacy.version));
    }
    let mut manifest = ProjectManifest::new(legacy_project_id, legacy.duration_seconds, legacy.fps);
    for track in legacy.tracks {
        let kind = match track.kind.as_str() {
            "screen" => TrackKind::Screen,
            "camera" => TrackKind::Camera,
            "microphone" => TrackKind::Microphone,
            "system_audio" => TrackKind::SystemAudio,
            other => return Err(ProjectDecodeError::UnknownLegacyTrackKind(other.to_owned())),
        };
        manifest.add_recording_track(kind, track.file);
    }
    manifest.validate()?;
    Ok(manifest)
}

pub fn seconds_to_ticks(seconds: f64) -> u64 {
    if !seconds.is_finite() || seconds <= 0.0 {
        return 0;
    }
    (seconds * TIMELINE_TICKS_PER_SECOND as f64)
        .round()
        .clamp(0.0, u64::MAX as f64) as u64
}

fn is_portable_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.starts_with('\\') {
        return false;
    }
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        return false;
    }
    !path
        .split(['/', '\\'])
        .any(|component| component.is_empty() || component == "." || component == "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_tracks_share_the_project_clock() {
        let mut project = ProjectManifest::new("recording-1", 12.5, 60);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Microphone, "microphone.wav");

        assert_eq!(project.duration_ticks, 12_500_000);
        assert!(project.validate().is_ok());
        assert!(project.tracks.iter().all(|track| {
            track.clips[0].timeline_start_ticks == 0
                && track.clips[0].duration_ticks == project.duration_ticks
        }));
    }

    #[test]
    fn combined_recording_exposes_embedded_audio_as_its_own_lane() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "recording.mp4");
        project.add_embedded_audio_track(
            "recording.mp4",
            Some(AudioWaveform {
                points_per_second: 50,
                peaks: vec![WaveformPeak(-10, 20)],
            }),
        );

        assert!(project.validate().is_ok());
        assert_eq!(project.tracks[1].name, "Mixed audio");
        assert_eq!(
            project.assets[0].relative_path,
            project.assets[1].relative_path
        );
    }

    #[test]
    fn rejects_parent_directory_asset_paths() {
        let mut project = ProjectManifest::new("recording-1", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "../screen.mp4");
        assert!(matches!(
            project.validate(),
            Err(ProjectValidationError::UnsafeAssetPath(_))
        ));
    }

    #[test]
    fn schema_round_trip_is_stable() {
        let mut project = ProjectManifest::new("recording-1", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let json = serde_json::to_string(&project).unwrap();
        let decoded: ProjectManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, project);
    }

    #[test]
    fn upgrades_version_two_with_default_clip_adjustments() {
        let version_two = br#"{
            "schema_version": 2,
            "project_id": "recording-1",
            "timebase": {"ticks_per_second": 1000000},
            "duration_ticks": 2000000,
            "frame_rate": {"numerator": 30, "denominator": 1},
            "assets": [{
                "id": "asset-screen", "kind": "video",
                "relative_path": "screen.mp4", "duration_ticks": 2000000
            }],
            "tracks": [{
                "id": "track-screen", "kind": "screen", "name": "Screen",
                "clips": [{
                    "id": "clip-screen", "asset_id": "asset-screen",
                    "timeline_start_ticks": 0, "source_start_ticks": 0,
                    "duration_ticks": 2000000
                }]
            }]
        }"#;
        let project = decode_manifest(version_two, "unused").unwrap();
        assert_eq!(project.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(
            project.tracks[0].clips[0].visual,
            VisualAdjustment::default()
        );
        assert_eq!(project.tracks[0].clips[0].audio, AudioAdjustment::default());
    }

    #[test]
    fn split_preserves_source_timing_and_is_non_destructive() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_500_000,
            })
            .unwrap();

        let clips = &project.tracks[0].clips;
        assert_eq!(clips.len(), 2);
        assert_eq!(clips[0].duration_ticks, 1_500_000);
        assert_eq!(clips[1].timeline_start_ticks, 1_500_000);
        assert_eq!(clips[1].source_start_ticks, 1_500_000);
        assert_eq!(clips[1].duration_ticks, 2_500_000);
        assert_eq!(project.assets.len(), 1);
    }

    #[test]
    fn rejected_edit_leaves_project_unchanged() {
        let mut project = ProjectManifest::new("recording-1", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        let original = project.clone();
        let result = project.apply_edit(EditOperation::TrimStart {
            clip_id: String::from("clip-screen"),
            delta_ticks: 2_000_000,
        });
        assert!(result.is_err());
        assert_eq!(project, original);
    }

    #[test]
    fn stitch_closes_track_gaps_in_timeline_order() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        project.tracks[0].clips[1].timeline_start_ticks = 2_000_000;
        project.tracks[0].clips[1].duration_ticks = 2_000_000;
        project
            .apply_edit(EditOperation::StitchTrack {
                track_id: String::from("track-screen"),
            })
            .unwrap();
        assert_eq!(project.tracks[0].clips[1].timeline_start_ticks, 1_000_000);
    }

    #[test]
    fn moving_visual_clip_reorders_and_packs_the_track() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        let moved_id = project.tracks[0].clips[1].id.clone();

        project
            .apply_edit(EditOperation::Move {
                clip_id: moved_id,
                delta_ticks: -1_000_000,
            })
            .unwrap();

        let clips = &project.tracks[0].clips;
        assert_eq!(clips[0].source_start_ticks, 1_000_000);
        assert_eq!(clips[0].timeline_start_ticks, 0);
        assert_eq!(clips[1].source_start_ticks, 0);
        assert_eq!(clips[1].timeline_start_ticks, 3_000_000);
    }

    #[test]
    fn deleting_visual_clip_closes_the_gap() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        let deleted_id = project.tracks[0].clips[0].id.clone();

        project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: deleted_id,
            })
            .unwrap();

        assert_eq!(project.tracks[0].clips.len(), 1);
        assert_eq!(project.tracks[0].clips[0].timeline_start_ticks, 0);
        assert_eq!(project.tracks[0].clips[0].source_start_ticks, 1_000_000);
    }

    #[test]
    fn audio_clips_can_be_freely_moved_and_deleted() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Microphone, "microphone.wav");

        project
            .apply_edit(EditOperation::TrimEnd {
                clip_id: String::from("clip-microphone"),
                delta_ticks: 1_000_000,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::Move {
                clip_id: String::from("clip-microphone"),
                delta_ticks: 500_000,
            })
            .unwrap();
        assert_eq!(project.tracks[0].clips[0].timeline_start_ticks, 500_000);

        project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: String::from("clip-microphone"),
            })
            .unwrap();
        assert!(project.tracks[0].clips.is_empty());
    }

    #[test]
    fn only_visual_clip_can_be_deleted() {
        let mut project = ProjectManifest::new("recording-1", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");

        project
            .apply_edit(EditOperation::DeleteClip {
                clip_id: String::from("clip-screen"),
            })
            .unwrap();
        assert!(project.tracks[0].clips.is_empty());
    }

    #[test]
    fn visual_and_audio_adjustments_are_typed_and_bounded() {
        let mut project = ProjectManifest::new("recording-1", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Microphone, "microphone.wav");

        project
            .apply_edit(EditOperation::SetCrop {
                clip_id: String::from("clip-screen"),
                left: 500,
                top: 100,
                right: 500,
                bottom: 100,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetAudio {
                clip_id: String::from("clip-microphone"),
                gain_milli: 1_250,
                muted: true,
            })
            .unwrap();
        assert_eq!(project.tracks[0].clips[0].visual.crop_left, 500);
        assert_eq!(project.tracks[1].clips[0].audio.gain_milli, 1_250);
        assert!(project.tracks[1].clips[0].audio.muted);

        assert!(matches!(
            project.apply_edit(EditOperation::SetAudio {
                clip_id: String::from("clip-screen"),
                gain_milli: 1_000,
                muted: false,
            }),
            Err(ProjectEditError::AdjustmentNotSupported)
        ));
    }

    #[test]
    fn track_mute_does_not_overwrite_clip_mute_settings() {
        let mut project = ProjectManifest::new("recording-1", 2.0, 30);
        project.add_recording_track(TrackKind::Microphone, "microphone.wav");
        project
            .apply_edit(EditOperation::SetAudio {
                clip_id: String::from("clip-microphone"),
                gain_milli: 1_250,
                muted: true,
            })
            .unwrap();

        project
            .apply_edit(EditOperation::SetTrackMuted {
                track_id: String::from("track-microphone"),
                muted: true,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetTrackMuted {
                track_id: String::from("track-microphone"),
                muted: false,
            })
            .unwrap();

        assert!(!project.tracks[0].muted);
        assert!(project.tracks[0].clips[0].audio.muted);
        assert_eq!(project.tracks[0].clips[0].audio.gain_milli, 1_250);
    }

    #[test]
    fn upgrades_version_one_recording_projects() {
        let legacy = br#"{
            "version": 1,
            "duration_seconds": 3.5,
            "fps": 30,
            "tracks": [
                {"kind": "screen", "file": "screen.mp4"},
                {"kind": "system_audio", "file": "system-audio.wav"}
            ]
        }"#;
        let project = decode_manifest(legacy, "legacy-recording").unwrap();
        assert_eq!(project.schema_version, CURRENT_SCHEMA_VERSION);
        assert_eq!(project.duration_ticks, 3_500_000);
        assert_eq!(project.tracks.len(), 2);
        assert_eq!(project.tracks[1].kind, TrackKind::SystemAudio);
    }

    #[test]
    fn summarizes_float_wav_into_bounded_peaks() {
        let samples = [-1.0f32, -0.5, 0.25, 0.75, -0.2, 0.1, 0.4, 1.0];
        let data_bytes = (samples.len() * 4) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&3u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&4u32.to_le_bytes());
        wav.extend_from_slice(&32u32.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(&32u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for sample in samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }

        let mut cursor = std::io::Cursor::new(wav);
        let waveform = summarize_float_wav(&mut cursor, 2).unwrap();
        assert_eq!(waveform.points_per_second, 2);
        assert_eq!(waveform.peaks.len(), 2);
        assert_eq!(waveform.peaks[0].0, -32767);
        assert!(waveform.peaks[0].1 > 24_000);
        assert!(waveform.peaks[1].1 > 32_000);
    }
}
