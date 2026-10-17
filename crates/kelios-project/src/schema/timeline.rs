use super::*;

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
    /// Source span is separate from the timeline span for retimed clips.
    /// Missing preserves the 1× behavior of existing projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_duration_ticks: Option<u64>,
    #[serde(default = "default_clip_speed_milli")]
    pub speed_milli: u16,
    #[serde(default)]
    pub visual: VisualAdjustment,
    #[serde(default)]
    pub audio: AudioAdjustment,
    /// Optional effect applied at the boundary between this screen clip and
    /// the next screen clip. Cut is represented by `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition_out: Option<ClipTransition>,
}

const fn default_clip_speed_milli() -> u16 {
    1_000
}

impl TimelineClip {
    pub fn source_duration_ticks(&self) -> u64 {
        self.source_duration_ticks.unwrap_or(self.duration_ticks)
    }

    pub fn source_offset_at(&self, timeline_offset_ticks: u64) -> u64 {
        ((u128::from(timeline_offset_ticks.min(self.duration_ticks))
            * u128::from(self.source_duration_ticks()))
            / u128::from(self.duration_ticks.max(1))) as u64
    }

    pub fn timeline_offset_at(&self, source_offset_ticks: u64) -> u64 {
        ((u128::from(source_offset_ticks.min(self.source_duration_ticks()))
            * u128::from(self.duration_ticks))
            / u128::from(self.source_duration_ticks().max(1))) as u64
    }
}
