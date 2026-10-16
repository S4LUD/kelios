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

mod export_branding;
pub use export_branding::{EXPORT_WATERMARK_SVG, export_watermark_layout};
mod video_effect_scopes;
pub use video_effect_scopes::{VideoFilterScope, ResolvedVideoFilterScope, TransitionEditScope, VideoCut};

pub const CURRENT_SCHEMA_VERSION: u32 = 22;
pub const MIN_CURSOR_SIZE_PERCENT: u16 = 50;
pub const MAX_CURSOR_SIZE_PERCENT: u16 = 200;
pub const fn default_cursor_size_percent() -> u16 {
    100
}
pub fn cursor_size_scale(percent: u16) -> f64 {
    f64::from(percent.clamp(MIN_CURSOR_SIZE_PERCENT, MAX_CURSOR_SIZE_PERCENT)) / 100.0
}
pub const TIMELINE_TICKS_PER_SECOND: u32 = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementDesign {
    pub kind: String,
    pub text: Option<String>,
    pub font_family: String,
    #[serde(default = "default_element_text_size")]
    pub text_size_percent: u16,
    #[serde(default)]
    pub text_style: ElementTextStyle,
    /// Visible artwork bounds as fractions of its vector canvas (0..10_000).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[u16; 4]>,
}

pub fn default_element_text_size() -> u16 { 100 }

/// Vector text styling; baked into the shared SVG used by preview and export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ElementTextStyle {
    pub font_size: u16,
    pub weight: u16,
    pub italic: bool,
    pub alignment: String,
    pub vertical_alignment: String,
    pub line_height_percent: u16,
    pub letter_spacing: i16,
    pub color_rgb: u32,
    pub effect: String,
}
impl Default for ElementTextStyle {
    fn default() -> Self { Self {font_size:76,weight:700,italic:false,alignment:"center".into(),vertical_alignment:"middle".into(),line_height_percent:120,letter_spacing:0,color_rgb:0xffffff,effect:"outline".into()} }
}
impl ElementTextStyle {
    pub fn is_valid(&self) -> bool {
        (8..=160).contains(&self.font_size) && matches!(self.weight,400|500|600|700|800)
            && matches!(self.alignment.as_str(),"left"|"center"|"right")
            && matches!(self.vertical_alignment.as_str(),"top"|"middle"|"bottom")
            && (80..=240).contains(&self.line_height_percent) && (-5..=30).contains(&self.letter_spacing)
            && self.color_rgb<=0xffffff && matches!(self.effect.as_str(),"none"|"outline"|"shadow")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub schema_version: u32,
    pub project_id: String,
    pub timebase: Timebase,
    pub duration_ticks: u64,
    pub frame_rate: FrameRate,
    pub assets: Vec<ProjectAsset>,
    /// Owned voice files retired from the library, pending Undo/recovery-safe cleanup.
    #[serde(default, skip_serializing_if="Vec::is_empty")]
    pub retired_voice_files: Vec<String>,
    /// Editable source for rasterized elements, keyed by immutable asset ID.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub element_designs: std::collections::BTreeMap<String, ElementDesign>,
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
    /// Derived voice assets retain an explicit reference to untouched audio.
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub original_audio_assets: std::collections::HashMap<String,String>,
    /// The last caption-derived voice lane, replaced only by explicit creation.
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub caption_voice_track_id:Option<String>,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub caption_voice_clip_ids:Vec<String>,
    /// Whether the first edited transcript is rendered as on-video captions.
    /// Transcript editing remains available when this is false.
    #[serde(default)]
    pub captions_enabled: bool,
    #[serde(default)]
    pub caption_style: CaptionStyle,
    #[serde(default)]
    pub output_canvas: OutputCanvas,
    #[serde(default)]
    pub video_adjustments: VideoAdjustments,
    #[serde(default,skip_serializing_if="std::collections::HashMap::is_empty")]
    pub clip_video_adjustments: std::collections::HashMap<String, VideoAdjustments>,
    /// Privacy-safe pointer activity captured alongside the untouched source.
    /// Coordinates are normalized to the recorded surface (0..=10_000).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactions: Vec<InteractionEvent>,
    /// Generated, non-destructive camera motion. Missing means no Auto-Zoom.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_zoom: Option<AutoZoomPlan>,
    /// Source-clock corrections. Timeline cuts/moves/speed changes resolve
    /// these through the original recording clips, never imported footage.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub zoom_overrides: Vec<ZoomOverride>,
    /// Immutable project-owned drawing versions; original sidecars stay intact.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drawing_documents: Vec<DrawingDocumentOverride>,
    /// Cursor and click feedback are reconstructed after screen transforms so
    /// vector edges remain sharp at every zoom level.
    #[serde(default)]
    pub pointer_overlay: bool,
    /// Recorded style preference; independent of global settings after saving.
    #[serde(default = "default_cursor_size_percent")]
    pub cursor_size_percent: u16,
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputAspect {
    #[default]
    Source,
    Wide,
    Square,
    Portrait,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionStyle {
    #[default]
    Box,
    Outline,
    Minimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanvasBackgroundMode { Color, VideoFill, BlurredVideo }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanvasAmbient {
    pub mode: CanvasBackgroundMode,
    pub blur_percent: u8,
    pub dim_percent: u8,
}
impl Default for CanvasAmbient {
    fn default() -> Self { Self {mode:CanvasBackgroundMode::Color,blur_percent:40,dim_percent:25} }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputCanvas {
    pub aspect: OutputAspect,
    /// Opaque sRGB value in 0xRRGGBB form.
    pub background_rgb: u32,
    /// Padding on every edge as a percentage of the shorter canvas side.
    pub padding_percent: u8,
    #[serde(default)]
    pub ambient: CanvasAmbient,
}

impl Default for OutputCanvas {
    fn default() -> Self {
        Self {
            aspect: OutputAspect::Source,
            background_rgb: 0x080910,
            padding_percent: 0,
            ambient: CanvasAmbient::default(),
        }
    }
}

impl OutputCanvas {
    pub fn dimensions(self, source_width: u32, source_height: u32) -> (u32, u32) {
        // Canvas changes add space around the selected export resolution; they
        // must not silently shrink the recording to make the new frame fit.
        let width = f64::from(source_width.max(2) & !1);
        let height = f64::from(source_height.max(2) & !1);
        let aspect = match self.aspect {
            OutputAspect::Source => width / height,
            OutputAspect::Wide => 16.0 / 9.0,
            OutputAspect::Square => 1.0,
            OutputAspect::Portrait => 9.0 / 16.0,
        };
        let unit_width = aspect.max(1.0);
        let unit_height = (1.0 / aspect).max(1.0);
        let padding = f64::from(self.padding_percent.min(20)) / 100.0 * 2.0;
        let short_side = (width / (unit_width - padding))
            .max(height / (unit_height - padding));
        let even_ceil = |value: f64| -> u32 {
            ((value / 2.0).ceil() as u32).saturating_mul(2).max(2) & !1
        };
        // Round the shorter side first, so even-sized codec frames still contain
        // every source pixel after the integer padding calculation.
        let short_side = f64::from(even_ceil(short_side));
        (even_ceil(short_side * unit_width), even_ceil(short_side * unit_height))
    }

    pub fn content_bounds(self, canvas_width: u32, canvas_height: u32) -> (u32, u32) {
        let inset = canvas_width.min(canvas_height) * u32::from(self.padding_percent) / 100;
        (
            canvas_width.saturating_sub(inset * 2).max(2) & !1,
            canvas_height.saturating_sub(inset * 2).max(2) & !1,
        )
    }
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
    /// App-owned shape rasters or derived audio, not reusable library entries.
    /// Shapes must be elements; generated audio uses normal audio tracks.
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
    #[serde(default = "transcript_segment_linked_default")]
    pub linked_media: bool,
    pub words: Vec<TranscriptWord>,
}

fn transcript_segment_linked_default() -> bool {
    true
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

/// Only explicitly supplied fields are changed, preserving concurrent edits
/// from independent controls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElementVisualPatch {
    pub position_x_milli: Option<i32>,
    pub position_y_milli: Option<i32>,
    pub scale_milli: Option<u16>,
    pub opacity_milli: Option<u16>,
    pub rotation_milli_degrees: Option<i32>,
    pub entrance_animation: Option<ElementAnimation>,
    pub exit_animation: Option<ElementAnimation>,
    pub animation_duration_ticks: Option<u64>,
}

impl ElementVisualPatch {
    pub fn between(previous: VisualAdjustment, next: VisualAdjustment) -> Self {
        Self {
            position_x_milli: (previous.position_x_milli != next.position_x_milli).then_some(next.position_x_milli),
            position_y_milli: (previous.position_y_milli != next.position_y_milli).then_some(next.position_y_milli),
            scale_milli: (previous.scale_milli != next.scale_milli).then_some(next.scale_milli),
            opacity_milli: (previous.opacity_milli != next.opacity_milli).then_some(next.opacity_milli),
            rotation_milli_degrees: (previous.rotation_milli_degrees != next.rotation_milli_degrees).then_some(next.rotation_milli_degrees),
            entrance_animation: (previous.entrance_animation != next.entrance_animation).then_some(next.entrance_animation),
            exit_animation: (previous.exit_animation != next.exit_animation).then_some(next.exit_animation),
            animation_duration_ticks: (previous.animation_duration_ticks != next.animation_duration_ticks).then_some(next.animation_duration_ticks),
        }
    }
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
    WhiteFlash,
    Blur,
    Gauss,
    MoveRight,
    MoveUp,
    MoveDown,
    Erase,
    SwipeLeft,
    SwipeRight,
    SwipeUp,
    SwipeDown,
    ZoomIn,
    ZoomOut,
    SwirlIn,
    SwirlOut,
}

impl TransitionKind {
    pub const ALL:[Self;18]=[Self::Fade,Self::DipToBlack,Self::WhiteFlash,Self::Blur,Self::Gauss,Self::SlideLeft,Self::MoveRight,Self::MoveUp,Self::MoveDown,Self::Erase,Self::SwipeLeft,Self::SwipeRight,Self::SwipeUp,Self::SwipeDown,Self::ZoomIn,Self::ZoomOut,Self::SwirlIn,Self::SwirlOut];
    pub fn key(self)->&'static str {match self {
        Self::Fade=>"fade",Self::DipToBlack=>"dip_to_black",Self::SlideLeft=>"slide_left",Self::WhiteFlash=>"white_flash",Self::Blur=>"blur",Self::Gauss=>"gauss",Self::MoveRight=>"move_right",Self::MoveUp=>"move_up",Self::MoveDown=>"move_down",Self::Erase=>"erase",Self::SwipeLeft=>"swipe_left",Self::SwipeRight=>"swipe_right",Self::SwipeUp=>"swipe_up",Self::SwipeDown=>"swipe_down",Self::ZoomIn=>"zoom_in",Self::ZoomOut=>"zoom_out",Self::SwirlIn=>"swirl_in",Self::SwirlOut=>"swirl_out"}}
    pub fn label(self)->&'static str {match self {
        Self::Fade=>"Overlap",Self::DipToBlack=>"Black Flash",Self::SlideLeft=>"Move Left",Self::WhiteFlash=>"White Flash",Self::Blur=>"Blur",Self::Gauss=>"Gauss",Self::MoveRight=>"Move Right",Self::MoveUp=>"Move Up",Self::MoveDown=>"Move Down",Self::Erase=>"Erase",Self::SwipeLeft=>"Swipe Left",Self::SwipeRight=>"Swipe Right",Self::SwipeUp=>"Swipe Up",Self::SwipeDown=>"Swipe Down",Self::ZoomIn=>"Zoom In",Self::ZoomOut=>"Zoom Out",Self::SwirlIn=>"Swirl In",Self::SwirlOut=>"Swirl Out"}}
    pub fn description(self)->&'static str {match self {
        Self::Fade=>"Blend the clips together",Self::DipToBlack=>"Pass through black",Self::WhiteFlash=>"Pass through white",Self::Blur=>"Blend with horizontal motion blur",Self::Gauss=>"Blend with a soft Gaussian blur",Self::SlideLeft|Self::MoveRight|Self::MoveUp|Self::MoveDown=>"Push both clips in this direction",Self::Erase=>"Reveal outward from the center",Self::SwipeLeft|Self::SwipeRight|Self::SwipeUp|Self::SwipeDown=>"Wipe across the outgoing clip",Self::ZoomIn=>"Blend while zooming in",Self::ZoomOut=>"Blend while zooming out",Self::SwirlIn=>"Twist inward into the next clip",Self::SwirlOut=>"Twist outward into the next clip"}}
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionTransform { Move, TrimStart, TrimEnd }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditOperation {
    SetScopedVideoAdjustment { scope: VideoFilterScope, property: VideoAdjustmentProperty, value: i16 },
    SetScopedVideoAdjustments { scope: VideoFilterScope, settings: VideoAdjustments },
    ResetScopedVideoAdjustments { scope: VideoFilterScope },
    SetTransitions { scope: TransitionEditScope, transition: Option<ClipTransition> },
    TransformSelection { ids: Vec<String>, mode: SelectionTransform, delta_ticks: i64 },
    SetZoomOverride { zoom: ZoomOverride },
    RemoveZoomOverride { id: String },
    PatchCameraLayout { clip_id: String, mask: Option<VisualMask>, composition: Option<CompositionRect> },
    SetDrawingDocument { asset_id: String, document: AnnotationDocument },
    ResetDrawingDocument { asset_id: String },
    SetVideoAdjustment { property: VideoAdjustmentProperty, value: i16 },
    ResetVideoAdjustments,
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
    MoveElementToTrack {
        clip_id: String,
        track_id: String,
        timeline_start_ticks: u64,
    },
    DuplicateElement { clip_id: String },
    DuplicateAudio { clip_id: String },
    /// Inserts a trimmed/settings-preserving copy immediately after a main clip.
    DuplicateVideo { clip_id: String },
    MoveAudioToTrack { clip_id: String, track_id: String, timeline_start_ticks: u64 },
    TrimAudioToVideoEnd { clip_id: String },
    DeleteClip {
        clip_id: String,
    },
    DeleteRange {
        start_ticks: u64,
        end_ticks: u64,
    },
    SetClipSpeed {
        clip_id: String,
        speed_milli: u16,
    },
    SetTrackSpeed {
        track_id: String,
        speed_milli: u16,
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
    PatchAudioFades {
        clip_id: String,
        fade_in_ticks: Option<u64>,
        fade_out_ticks: Option<u64>,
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
    PatchElementVisual {
        clip_id: String,
        patch: ElementVisualPatch,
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
    SetCaptionsEnabled {
        enabled: bool,
    },
    SetCaptionStyle {
        style: CaptionStyle,
    },
    AddCaption {
        start_ticks: u64,
        end_ticks: u64,
        text: String,
    },
    RemoveCaption {
        segment_id: String,
    },
    SetCaptionTiming {
        segment_id: String,
        start_ticks: u64,
        end_ticks: u64,
    },
    UpdateCaption {
        transcript_id: String,
        segment_id: String,
        text: String,
        start_ticks: u64,
        end_ticks: u64,
    },
    SetOutputCanvas {
        canvas: OutputCanvas,
    },
    SetCanvasAmbient {
        settings: CanvasAmbient,
    },
    PatchOutputCanvas {
        aspect: Option<OutputAspect>,
        background_rgb: Option<u32>,
        padding_percent: Option<u8>,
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
            retired_voice_files: Vec::new(),
            element_designs: Default::default(),
            tracks: Vec::new(),
            recording_source_asset_id: None,
            transcripts: Vec::new(),
            original_audio_assets: Default::default(),
            caption_voice_track_id:None,
            caption_voice_clip_ids:Vec::new(),
            captions_enabled: false,
            caption_style: CaptionStyle::default(),
            output_canvas: OutputCanvas::default(),
            video_adjustments: VideoAdjustments::default(),
            clip_video_adjustments: Default::default(),
            interactions: Vec::new(),
            auto_zoom: None,
            zoom_overrides: Vec::new(),
            drawing_documents: Vec::new(),
            pointer_overlay: false,
            cursor_size_percent: default_cursor_size_percent(),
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
                source_duration_ticks: None,
                speed_milli: 1_000,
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
                source_duration_ticks: None,
                speed_milli: 1_000,
                visual: VisualAdjustment::default(),
                audio: AudioAdjustment::default(),
                transition_out: None,
            }],
        });
    }

    pub fn duration_seconds(&self) -> f64 {
        self.duration_ticks as f64 / self.timebase.ticks_per_second as f64
    }

    /// Imported video sound follows its owning clip without a duplicate,
    /// independently editable audio timeline that could drift after cuts.
    pub fn imported_video_audio_asset(&self, video_id: &str) -> Option<&ProjectAsset> {
        let video = self.assets.iter().find(|asset| asset.id == video_id
            && asset.kind == AssetKind::Video && asset.display_name.is_some() && !asset.is_element)?;
        self.assets.iter().find(|asset| asset.kind == AssetKind::Audio
            && asset.display_name.is_none() && asset.relative_path == video.relative_path)
    }

    pub fn register_imported_video_audio(&mut self, video_id: &str, waveform: Option<AudioWaveform>) {
        if self.imported_video_audio_asset(video_id).is_some() { return; }
        let Some(video) = self.assets.iter().find(|asset| asset.id == video_id && asset.kind == AssetKind::Video).cloned() else { return; };
        let mut id = format!("{}-embedded-audio", video.id);
        while self.assets.iter().any(|asset| asset.id == id) { id.push('-'); }
        self.assets.push(ProjectAsset { id, kind: AssetKind::Audio, display_name: None,
            is_element: false, generated: false, relative_path: video.relative_path,
            duration_ticks: video.duration_ticks, waveform });
    }

    pub fn clip_has_audio(&self, clip_id: &str) -> bool {
        self.tracks.iter().flat_map(|track| &track.clips).find(|clip| clip.id == clip_id)
            .is_some_and(|clip| self.assets.iter().any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Audio)
                || self.imported_video_audio_asset(&clip.asset_id).is_some())
    }

    pub fn audio_clips(&self) -> Vec<(&ProjectTrack, &TimelineClip, &ProjectAsset)> {
        let mut result = Vec::new();
        for track in &self.tracks { for clip in &track.clips {
            if matches!(track.kind, TrackKind::Microphone | TrackKind::SystemAudio | TrackKind::Audio | TrackKind::SoundEffects | TrackKind::GeneratedVoice) {
                if let Some(asset) = self.assets.iter().find(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Audio) {
                    result.push((track, clip, asset));
                }
            } else if matches!(track.kind, TrackKind::Screen | TrackKind::Media) {
                if let Some(asset) = self.imported_video_audio_asset(&clip.asset_id) { result.push((track, clip, asset)); }
            }
        } }
        result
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
                .saturating_add(clip.source_offset_at(timeline_ticks - clip.timeline_start_ticks)),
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
            let source_end = clip
                .source_start_ticks
                .saturating_add(clip.source_duration_ticks());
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
                        at_ticks: clip.timeline_start_ticks.saturating_add(
                            clip.timeline_offset_at(event.at_ticks - clip.source_start_ticks),
                        ),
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
        self.edited_timeline_auto_zoom()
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
mod editing_overlays;
pub use editing_overlays::*;
mod auto_zoom;
mod video_adjustments;
pub use video_adjustments::*;

/// Legacy camera clips have no recorded placement. Resolve a single stable
/// fallback in both renderers instead of showing it only in the preview.
pub fn default_camera_composition(mask: VisualMask, source_aspect: f64) -> CompositionRect {
    let aspect = if source_aspect.is_finite() && source_aspect > 0.0 { source_aspect } else { 16.0 / 9.0 };
    let (width, height) = if mask == VisualMask::Circle {
        if aspect >= 1.0 { (240.0 / aspect, 240.0) } else { (240.0, 240.0 * aspect) }
    } else { (240.0, 240.0) };
    let width_milli = width.round().clamp(1.0, 980.0) as u16;
    let height_milli = height.round().clamp(1.0, 980.0) as u16;
    CompositionRect { x_milli: 980 - width_milli, y_milli: 980 - height_milli, width_milli, height_milli }
}
mod decode;
mod duration;
mod encoding;
pub use encoding::*;
mod edits;
mod selection;
mod narration;
pub use narration::{NarrationOptions, NarrationVoice, NARRATION_VOICES};
mod validation;
mod waveform;

pub use annotations::*;
pub use auto_zoom::*;
pub use decode::*;
mod creator_captions;
pub use creator_captions::{caption_chunks, caption_word, generated_captions};
mod creator_tools;
pub use creator_tools::{BrandPreset,CleanupCandidate,cleanup_candidates,cleanup_edits,social_version};
pub use edits::ProjectEditError;
pub use validation::ProjectValidationError;
pub use waveform::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod editing_overlays_tests;
