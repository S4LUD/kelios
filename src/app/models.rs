use super::*;

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(super) struct StatusInfo {
    pub(super) recording: bool,
    #[serde(default)]
    pub(super) paused: bool,
    #[serde(default)]
    pub(super) mic_enabled: bool,
    #[serde(default)]
    pub(super) mic_muted: bool,
    #[serde(default)]
    pub(super) mic_level: f32,
    #[serde(default)]
    pub(super) live_preview: bool,
    #[serde(default)]
    pub(super) annotation_active: bool,
    #[serde(default)]
    pub(super) annotations_visible: bool,
    pub(super) fps: u32,
    pub(super) elapsed_ms: u64,
    pub(super) frames_captured: u64,
    pub(super) frames_encoded: u64,
    pub(super) frames_dropped: u64,
    pub(super) zoom_active: bool,
    pub(super) zoom_scale: f32,
    pub(super) zoom_preset: String,
    #[serde(default)]
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AnnotationSceneArgs {
    pub(super) scene: AnnotationScene,
    pub(super) committed: bool,
}

#[derive(Serialize)]
pub(super) struct RecordingMicMuteArgs {
    pub(super) muted: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct RecordingDone {
    pub(super) output_path: String,
    pub(super) format: String,
    pub(super) fps: u32,
    pub(super) duration_s: f64,
    #[serde(default)]
    pub(super) audio: bool,
    #[serde(default)]
    pub(super) separate_media: bool,
    #[serde(default)]
    pub(super) track_count: usize,
}

#[derive(Deserialize, Clone, Default)]
pub(super) struct AudioDevice {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
}

#[derive(Deserialize, Clone, Default)]
pub(super) struct AudioDeviceLists {
    #[serde(default)]
    pub(super) outputs: Vec<AudioDevice>,
    #[serde(default)]
    pub(super) inputs: Vec<AudioDevice>,
}

#[derive(Deserialize, Clone, Default)]
pub(super) struct CameraDevice {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(super) struct CaptureTargetInfo {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
    #[serde(default)]
    pub(super) kind: String,
    #[serde(default)]
    pub(super) width: u32,
    #[serde(default)]
    pub(super) height: u32,
    #[serde(default)]
    pub(super) primary: bool,
}

#[derive(Serialize)]
pub(super) struct PathArgs {
    pub(super) path: String,
}

/// Minimal ack for commands that only report success/failure in-band.
#[derive(Deserialize)]
pub(super) struct Ack {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

/// Optional device selector for the media commands.
#[derive(Serialize)]
pub(super) struct DeviceArgs {
    pub(super) device: Option<String>,
}

#[derive(Serialize)]
pub(super) struct CameraBackgroundArgs {
    pub(super) kind: String,
}

#[derive(Deserialize)]
pub(super) struct StringResp {
    pub(super) ok: bool,
    pub(super) data: Option<String>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct MeterArgs {
    pub(super) enabled: bool,
    pub(super) device: Option<String>,
    pub(super) gain: f32,
}

#[derive(Serialize)]
pub(super) struct CornerArgs {
    pub(super) corner: String,
}

#[derive(Serialize)]
pub(super) struct BubbleResizeArgs {
    pub(super) delta: i32,
}

#[derive(Deserialize)]
pub(super) struct BubbleAppearance {
    pub(super) circle: bool,
}

#[derive(Deserialize)]
pub(super) struct BubbleAppearanceResp {
    pub(super) ok: bool,
    pub(super) data: Option<BubbleAppearance>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartArgs<'a> {
    pub(super) format: &'a str,
    pub(super) fps: &'a str,
    pub(super) capture_target: Option<String>,
    pub(super) mic: bool,
    pub(super) system: bool,
    pub(super) mic_device: Option<String>,
    pub(super) system_device: Option<String>,
    pub(super) mic_gain: f32,
    pub(super) system_gain: f32,
    pub(super) voice_processing: &'a str,
    pub(super) corner: String,
    pub(super) separate_media: bool,
    pub(super) live_preview: bool,
}

/// Mirrors the engine's `OpResult<T>` payload (errors ride in-band).
#[derive(Deserialize)]
pub(super) struct StartResp {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct StopResp {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditorSessionInfo {
    pub(super) output_path: String,
    pub(super) project: ProjectManifest,
    pub(super) asset_paths: Vec<EditorAssetPath>,
    #[serde(default)]
    pub(super) recovery_notice: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct EditorAssetPath {
    pub(super) asset_id: String,
    pub(super) path: String,
    #[serde(default)]
    pub(super) thumbnail_path: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditorEditResp {
    pub(super) ok: bool,
    pub(super) data: Option<EditorEditResult>,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditorEditResult {
    pub(super) project: ProjectManifest,
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
}

#[derive(Deserialize)]
pub(super) struct EditorHistoryState {
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(super) struct EditorExportStatus {
    pub(super) state: String,
    pub(super) progress_milli: u64,
    pub(super) destination: Option<String>,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditorExportResp {
    pub(super) ok: bool,
    pub(super) data: Option<EditorExportStatus>,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EditorRenameResp {
    pub(super) ok: bool,
    pub(super) data: Option<EditorSessionInfo>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct EditorRenameArgs {
    pub(super) name: String,
}

#[derive(Serialize)]
pub(super) struct EditorEditArgs {
    pub(super) operation: EditOperation,
}

#[derive(Serialize)]
pub(super) struct WorkspaceArgs {
    pub(super) editor: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct EditorRecordingEntry {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) thumbnail_path: Option<String>,
    pub(super) duration_s: Option<f64>,
    pub(super) track_count: usize,
    pub(super) size_bytes: u64,
}

#[derive(Clone, PartialEq)]
pub(super) struct PendingRecordingDeletion {
    pub(super) path: String,
    pub(super) name: String,
}

#[derive(Clone, PartialEq)]
pub(super) struct EditorPreviewAudio {
    pub(super) key: String,
    pub(super) source: String,
    pub(super) timeline_start: f64,
    pub(super) timeline_end: f64,
    pub(super) source_start: f64,
    pub(super) volume: f64,
    pub(super) muted: bool,
}

#[derive(Clone, PartialEq)]
pub(super) struct EditorPreviewVideo {
    pub(super) clip_id: String,
    pub(super) source: String,
    pub(super) timeline_start: f64,
    pub(super) timeline_end: f64,
    pub(super) source_start: f64,
    pub(super) duration: f64,
    pub(super) project_duration: f64,
    pub(super) style: String,
    pub(super) active: bool,
    pub(super) has_next: bool,
}

#[derive(Clone, PartialEq)]
pub(super) struct TimelineClipDrag {
    pub(super) clip_id: String,
    pub(super) element_id: String,
    pub(super) pointer_id: i32,
    pub(super) pointer_start_x: f64,
    pub(super) original_start_ticks: u64,
    pub(super) proposed_start_ticks: u64,
    pub(super) duration_ticks: u64,
    pub(super) ripple: bool,
    pub(super) committing: bool,
}

#[derive(Deserialize)]
pub(super) struct EditorRecordingListResp {
    pub(super) ok: bool,
    pub(super) data: Option<Vec<EditorRecordingEntry>>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CountdownOverlayArgs {
    pub(super) value: u64,
}

#[derive(Deserialize)]
pub(super) struct CountdownState {
    pub(super) value: u64,
    pub(super) skipped: bool,
}
