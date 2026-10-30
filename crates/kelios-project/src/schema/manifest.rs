use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub schema_version: u32,
    pub project_id: String,
    pub timebase: Timebase,
    pub duration_ticks: u64,
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub timeline_pauses: Vec<TimelinePause>,
    /// Last whole-track speed, independent of later per-clip speed edits.
    /// Missing in older manifests; infer their uniform main-track speed.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub timeline_speed_milli: Option<u16>,
    pub frame_rate: FrameRate,
    pub assets: Vec<ProjectAsset>,
    /// Owned voice files retired from the library, pending Undo/recovery-safe cleanup.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired_voice_files: Vec<String>,
    /// Sentence audio ranges, keyed by immutable voice asset. Editing guides
    /// only: these are not captions and are never burned into exports.
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty")]
    pub narration_guides:std::collections::BTreeMap<String,Vec<StoryCue>>,
    /// Editable source for rasterized elements, keyed by immutable asset ID.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub element_designs: std::collections::BTreeMap<String, ElementDesign>,
    pub tracks: Vec<ProjectTrack>,
    /// Disjoint, persistent groups of clip IDs and `caption-segment:<id>` IDs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_clips: Vec<Vec<String>>,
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
    pub original_audio_assets: std::collections::HashMap<String, String>,
    /// The last caption-derived voice lane, replaced only by explicit creation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption_voice_track_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub caption_voice_clip_ids: Vec<String>,
    /// Whether the first edited transcript is rendered as on-video captions.
    /// Transcript editing remains available when this is false.
    #[serde(default)]
    pub captions_enabled: bool,
    #[serde(default)]
    pub caption_style: CaptionStyle,
    #[serde(default)]
    pub caption_highlight: CaptionHighlight,
    #[serde(default,skip_serializing_if="std::collections::BTreeMap::is_empty")]
    pub caption_word_sync: std::collections::BTreeMap<String,CaptionSync>,
    #[serde(default)]
    pub output_canvas: OutputCanvas,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas_pattern: Option<CanvasPattern>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub canvas_follow: Option<CanvasFollowPlan>,
    #[serde(default)]
    pub video_adjustments: VideoAdjustments,
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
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

impl ProjectManifest {
    /// A real, empty editing project. No capture device or placeholder asset.
    pub fn blank(project_id: impl Into<String>) -> Self {
        let mut project = Self::new(project_id, 0.0, 30);
        project.tracks.push(ProjectTrack {
            id: "track-screen".into(), kind: TrackKind::Screen,
            name: "Video".into(), muted: false, clips: Vec::new(),
        });
        project
    }

    pub fn new(project_id: impl Into<String>, duration_seconds: f64, fps: u32) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            project_id: project_id.into(),
            timebase: Timebase::default(),
            duration_ticks: seconds_to_ticks(duration_seconds),
            timeline_pauses: Vec::new(),
            timeline_speed_milli: Some(1000),
            frame_rate: FrameRate {
                numerator: fps,
                denominator: 1,
            },
            assets: Vec::new(),
            retired_voice_files: Vec::new(),
            narration_guides:Default::default(),
            element_designs: Default::default(),
            tracks: Vec::new(),
            linked_clips: Vec::new(),
            recording_source_asset_id: None,
            transcripts: Vec::new(),
            original_audio_assets: Default::default(),
            caption_voice_track_id: None,
            caption_voice_clip_ids: Vec::new(),
            captions_enabled: false,
            caption_style: CaptionStyle::default(),
            caption_highlight: CaptionHighlight::default(),
            caption_word_sync: Default::default(),
            output_canvas: OutputCanvas::default(),
            canvas_pattern: None,
            canvas_follow: None,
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

    pub fn duration_seconds(&self) -> f64 {
        self.duration_ticks as f64 / self.timebase.ticks_per_second as f64
    }
}
