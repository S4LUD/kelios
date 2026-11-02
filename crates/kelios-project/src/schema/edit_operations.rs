use super::*;

/// Serializable, deterministic operations shared by the manual editor and
/// future AI edit planner. All operations preserve the original assets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionTransform {
    Move,
    TrimStart,
    TrimEnd,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditOperation {
    FitMediaToCaptions {
        clip_id:String,
        transcript_id:String,
        first_segment_id:String,
        #[serde(default)] last_segment_id:Option<String>,
        adjust_neighbors:bool,
    },
    SetTimelinePause { pause: TimelinePause },
    RemoveTimelinePause { id: String },
    LinkClips { ids: Vec<String> },
    UnlinkClips { ids: Vec<String> },
    DeleteSelection { ids: Vec<String> },
    SetReelsLayout { layout: ReelsLayout },
    SetScopedVideoAdjustment {
        scope: VideoFilterScope,
        property: VideoAdjustmentProperty,
        value: i16,
    },
    SetScopedVideoAdjustments {
        scope: VideoFilterScope,
        settings: VideoAdjustments,
    },
    ResetScopedVideoAdjustments {
        scope: VideoFilterScope,
    },
    SetTransitions {
        scope: TransitionEditScope,
        transition: Option<ClipTransition>,
    },
    TransformSelection {
        ids: Vec<String>,
        mode: SelectionTransform,
        delta_ticks: i64,
    },
    SetZoomOverride {
        zoom: ZoomOverride,
    },
    RemoveZoomOverride {
        id: String,
    },
    PatchCameraLayout {
        clip_id: String,
        mask: Option<VisualMask>,
        composition: Option<CompositionRect>,
    },
    SetDrawingDocument {
        asset_id: String,
        document: AnnotationDocument,
    },
    ResetDrawingDocument {
        asset_id: String,
    },
    SetVideoAdjustment {
        property: VideoAdjustmentProperty,
        value: i16,
    },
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
    DuplicateElement {
        clip_id: String,
    },
    DuplicateAudio {
        clip_id: String,
    },
    /// Inserts a trimmed/settings-preserving copy immediately after a main clip.
    DuplicateVideo {
        clip_id: String,
    },
    MoveAudioToTrack {
        clip_id: String,
        track_id: String,
        timeline_start_ticks: u64,
    },
    TrimAudioToVideoEnd {
        clip_id: String,
    },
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
    SetCaptionHighlight {enabled:bool,color_rgb:u32},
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
    SetCanvasPattern {
        settings: Option<CanvasPattern>,
    },
    SetCanvasFraming {
        settings: CanvasFraming,
    },
    SetCanvasFollow {
        settings: Option<CanvasFollowSettings>,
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
