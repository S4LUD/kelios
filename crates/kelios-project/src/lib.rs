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
mod camera_picture;
pub use camera_picture::{CameraFilter, CameraPicture};
pub use export_branding::{EXPORT_WATERMARK_SVG, export_watermark_layout};
pub mod filter_presets;
mod video_effect_scopes;
mod caption_word_alignment;
mod links;
#[cfg(test)] mod linked_timeline_tests;
pub use video_effect_scopes::{
    ResolvedVideoFilterScope, TransitionEditScope, VideoCut, VideoFilterScope,
};

pub const CURRENT_SCHEMA_VERSION: u32 = 33;
mod pauses;
pub use pauses::{TimelinePause,PauseSpan,PauseMap,PauseSample};
#[cfg(test)] mod pause_tests;
pub const MIN_CURSOR_SIZE_PERCENT: u16 = 50;
pub const MAX_CURSOR_SIZE_PERCENT: u16 = 200;
pub const fn default_cursor_size_percent() -> u16 {
    100
}
pub fn cursor_size_scale(percent: u16) -> f64 {
    f64::from(percent.clamp(MIN_CURSOR_SIZE_PERCENT, MAX_CURSOR_SIZE_PERCENT)) / 100.0
}
pub const TIMELINE_TICKS_PER_SECOND: u32 = 1_000_000;
#[cfg(test)] mod region_blur_tests;

#[path = "schema/elements.rs"]
mod elements_schema;
pub use elements_schema::{ElementDesign, ElementTextStyle, default_element_text_size};

#[path = "schema/manifest.rs"]
mod manifest_schema;
pub use manifest_schema::ProjectManifest;

#[path = "schema/canvas.rs"]
mod canvas_schema;
mod reels;
pub use reels::{ReelsLayout, ReelsRegions};
pub use canvas_schema::{CanvasAmbient, CanvasBackgroundMode, CanvasPattern, CanvasFit, CanvasFraming, CanvasPlacement, OutputAspect, OutputCanvas};

#[path = "schema/assets.rs"]
mod assets_schema;
pub use assets_schema::{AssetKind, AudioWaveform, ProjectAsset, WaveformPeak};

#[path = "schema/timeline.rs"]
mod timeline_schema;
pub use timeline_schema::{FrameRate, ProjectTrack, Timebase, TimelineClip, TrackKind};

#[path = "schema/transcripts.rs"]
mod transcripts_schema;
pub use transcripts_schema::{CaptionStyle, TranscriptSegment, TranscriptTrack, TranscriptWord};
mod caption_highlight;
mod caption_layout;
pub use caption_layout::{CaptionLayout, caption_layout};
pub use caption_highlight::{CaptionHighlight, CaptionSync, SyncedCaptionWord, CaptionSyncState};
#[cfg(test)] mod caption_highlight_tests;

#[path = "schema/visual.rs"]
mod visual_schema;
pub use visual_schema::{
    CompositionRect, ElementAnimation, ElementVisualPatch, VisualAdjustment, VisualMask, RegionBlur,
    default_camera_composition,
};

#[path = "schema/transitions.rs"]
mod transitions_schema;
pub use transitions_schema::{ClipTransition, TransitionKind};

#[path = "schema/audio.rs"]
mod audio_schema;
pub use audio_schema::AudioAdjustment;

#[path = "schema/edit_operations.rs"]
mod edit_operations_schema;
pub use edit_operations_schema::{EditOperation, SelectionTransform};

#[path = "schema/recording.rs"]
mod recording_schema;
pub use recording_schema::RecordingSourceTime;

mod annotations;
mod editing_overlays;
pub use editing_overlays::*;
mod auto_zoom;
mod canvas_follow;
pub use canvas_follow::{CanvasFollowMode,CanvasFollowSettings,CanvasFollowPoint,CanvasFollowPlan};
mod video_adjustments;
pub use video_adjustments::*;

mod decode;
mod duration;
mod encoding;
pub use encoding::*;
mod edits;
mod narration;
mod story;
pub use story::StoryCue;
mod voxcpm;
pub use voxcpm::{VoxCpmMode, VoxCpmOptions,VoiceDevice,VoiceExecution};
mod selection;
pub use narration::{NARRATION_VOICES, NarrationOptions, NarrationVoice};
mod validation;
mod waveform;

pub use annotations::*;
pub use auto_zoom::*;
pub use decode::*;
mod creator_captions;
pub use creator_captions::{caption_chunks, caption_word, generated_captions};
mod creator_tools;
pub use creator_tools::{
    BrandPreset, CleanupCandidate, cleanup_candidates, cleanup_edits, social_version,
};
pub use edits::ProjectEditError;
pub use validation::ProjectValidationError;
pub use waveform::*;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod blank_project_tests;
#[cfg(test)]
mod inserted_transition_tests;
#[cfg(test)]
mod editing_overlays_tests;
#[cfg(test)]
mod canvas_pattern_tests;
#[cfg(test)]
mod canvas_framing_tests;
#[cfg(test)]
mod canvas_follow_tests;
