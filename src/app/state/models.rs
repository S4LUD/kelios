use super::*;

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(super) struct StatusInfo {
    #[serde(default)]
    pub(super) saving: bool,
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
    pub(super) mic_device: String,
    pub(super) camera_available: bool,
    #[serde(default)]
    pub(super) camera_enabled: bool,
    #[serde(default)]
    pub(super) camera_device: String,
    #[serde(default)]
    pub(super) camera_background: String,
    #[serde(default = "default_camera_background_color")]
    pub(super) camera_background_color: String,
    #[serde(default)]
    pub(super) camera_mirror: bool,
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
    #[serde(default)]
    pub(super) warning: Option<String>,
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

#[derive(Serialize)]
pub(super) struct RecordingToggleArgs {
    pub(super) enabled: bool,
}

#[derive(Serialize)]
pub(super) struct RecordingMenuArgs {
    pub(super) menu: Option<String>,
    pub(super) anchor_x: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(super) struct AppPreferences {
    pub(super) cursor_size_percent: u16,
    pub(super) theme: String,
    pub(super) format: String,
    pub(super) fps: String,
    pub(super) separate_media: bool,
    pub(super) live_preview: bool,
    pub(super) auto_zoom_enabled: bool,
    pub(super) auto_zoom_intensity: String,
    pub(super) auto_zoom_motion: String,
    pub(super) countdown_seconds: u64,
    pub(super) microphone_enabled: bool,
    pub(super) microphone_device: String,
    pub(super) microphone_gain: u32,
    pub(super) voice_processing: String,
    pub(super) noise_suppression: String,
    pub(super) system_audio_enabled: bool,
    pub(super) system_audio_device: String,
    pub(super) system_audio_gain: u32,
    pub(super) camera_device: String,
    pub(super) camera_background: String,
    pub(super) camera_background_name: String,
    pub(super) camera_background_path: String,
    pub(super) camera_background_color: String,
    pub(super) camera_mirror: bool,
    pub(super) camera_corner: String,
    pub(super) camera_shape: String,
    pub(super) camera_size_index: usize,
    pub(super) notifications_enabled: bool,
    pub(super) minimize_while_recording: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme: String::from("system"),
            format: String::from("mp4"),
            fps: String::from("auto"),
            separate_media: true,
            live_preview: false,
            cursor_size_percent: kelios_project::default_cursor_size_percent(),
            auto_zoom_enabled: true,
            auto_zoom_intensity: String::from("balanced"),
            auto_zoom_motion: String::from("smooth"),
            countdown_seconds: 3,
            microphone_enabled: false,
            microphone_device: String::new(),
            microphone_gain: 100,
            voice_processing: String::from("standard"),
            noise_suppression: String::from("deepfilternet3"),
            system_audio_enabled: true,
            system_audio_device: String::new(),
            system_audio_gain: 100,
            camera_device: String::new(),
            camera_background: String::from("none"),
            camera_background_name: String::new(),
            camera_background_path: String::new(),
            camera_background_color: String::from("#4d4291"),
            camera_mirror: false,
            camera_corner: String::from("br"),
            camera_shape: String::from("circle"),
            camera_size_index: 1,
            notifications_enabled: true,
            minimize_while_recording: true,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct PreferencesResp {
    pub(super) ok: bool,
    pub(super) data: Option<AppPreferences>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct PreferencesArgs {
    pub(super) preferences: AppPreferences,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct RecordingDone {
    #[serde(default)]
    pub(super) audio_processing_warning: Option<String>,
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

#[derive(Deserialize, Clone, Default, PartialEq, Eq)]
pub(super) struct AudioDevice {
    #[serde(default)]
    pub(super) id: String,
    #[serde(default)]
    pub(super) name: String,
}

#[derive(Deserialize, Clone, Default, PartialEq, Eq)]
pub(super) struct AudioDeviceLists {
    pub(super) outputs: Vec<AudioDevice>,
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
    pub(super) path: Option<String>,
    pub(super) color: Option<String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct TeleprompterDocument {
    pub(super) script: String,
    pub(super) speed: f64,
    pub(super) font_size: u32,
    pub(super) line_height: f64,
    pub(super) opacity: u32,
    pub(super) alignment: String,
    pub(super) mirrored: bool,
}

impl Default for TeleprompterDocument {
    fn default() -> Self {
        Self {
            script: String::new(),
            speed: 48.0,
            font_size: 42,
            line_height: 1.5,
            opacity: 82,
            alignment: String::from("left"),
            mirrored: false,
        }
    }
}

#[derive(Clone, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub(super) struct TeleprompterSnapshot {
    pub(super) document: TeleprompterDocument,
    pub(super) visible: bool,
    pub(super) playing: bool,
    pub(super) revision: u64,
    pub(super) reset_revision: u64,
}

#[derive(Deserialize)]
pub(super) struct TeleprompterResp {
    pub(super) ok: bool,
    pub(super) data: Option<TeleprompterSnapshot>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct TeleprompterSaveArgs {
    pub(super) document: TeleprompterDocument,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct NotesDocument {
    pub(super) text: String,
    pub(super) font_size: u32,
    pub(super) opacity: u32,
}

impl Default for NotesDocument {
    fn default() -> Self {
        Self { text: String::new(), font_size: 20, opacity: 85 }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct NotesSnapshot {
    pub(super) document: NotesDocument,
    pub(super) visible: bool,
    pub(super) revision: u64,
}

#[derive(Deserialize)]
pub(super) struct NotesSaveResp {
    pub(super) ok: bool,
    pub(super) data: Option<NotesSnapshot>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct NotesSaveArgs {
    pub(super) document: NotesDocument,
}

#[derive(Serialize)]
pub(super) struct TeleprompterPlayingArgs {
    pub(super) playing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TeleprompterStateArgs {
    pub(super) after_revision: Option<u64>,
}

fn default_camera_background_color() -> String {
    String::from("#4d4291")
}

#[derive(Serialize)]
pub(super) struct RecordingMenuSizeArgs {
    pub(super) height: f64,
}

#[derive(Serialize)]
pub(super) struct DeleteConfirmationArgs {
    pub(super) open: bool,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct CaptureRegionSelection {
    pub(super) display_id: String,
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) width: u32,
    pub(super) height: u32,
}

#[derive(Deserialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct AreaPickerRequest {
    pub(super) active: bool,
    pub(super) request_id: u64,
    pub(super) display_width: u32,
    pub(super) display_height: u32,
    pub(super) initial_selection: Option<CaptureRegionSelection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AreaPickerPoll {
    pub(super) completed: bool,
    pub(super) request_id: u64,
    pub(super) selection: Option<CaptureRegionSelection>,
}

#[derive(Deserialize)]
pub(super) struct AreaPickerStartResp {
    pub(super) ok: bool,
    pub(super) data: Option<u64>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AreaPickerRect {
    pub(super) left: f64,
    pub(super) top: f64,
    pub(super) width: f64,
    pub(super) height: f64,
    pub(super) viewport_width: f64,
    pub(super) viewport_height: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CompleteAreaPickerArgs {
    pub(super) request_id: u64,
    pub(super) rect: Option<AreaPickerRect>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BeginAreaPickerArgs {
    pub(super) display_id: Option<String>,
    pub(super) initial_region: Option<CaptureRegionSelection>,
}

#[derive(Serialize)]
pub(super) struct CapturePreviewStartArgs {
    pub(super) ids: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct StringResp {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BackgroundChoiceResp {
    pub(super) ok: bool,
    pub(super) data: Option<BackgroundChoice>,
    pub(super) error: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BackgroundChoice {
    pub(super) name: String,
    pub(super) path: String,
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BubbleAppearanceArgs {
    pub(super) shape: String,
    pub(super) size_index: usize,
}

#[derive(Deserialize)]
pub(super) struct BubbleAppearance {
    pub(super) shape: String,
    #[serde(default)]
    pub(super) size_index: usize,
}

#[derive(Deserialize)]
pub(super) struct BubbleAppearanceResp {
    pub(super) ok: bool,
    pub(super) data: Option<BubbleAppearance>,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct StartArgs<'a> {
    pub(super) format: &'a str,
    pub(super) fps: &'a str,
    pub(super) capture_target: Option<String>,
    pub(super) capture_region: Option<CaptureRegionSelection>,
    pub(super) mic: bool,
    pub(super) system: bool,
    pub(super) mic_device: Option<String>,
    pub(super) system_device: Option<String>,
    pub(super) camera_device: Option<String>,
    pub(super) mic_gain: f32,
    pub(super) system_gain: f32,
    pub(super) voice_processing: &'a str,
    pub(super) noise_suppression: &'a str,
    pub(super) corner: String,
    pub(super) separate_media: bool,
    pub(super) live_preview: bool,
    pub(super) auto_zoom_enabled: bool,
    pub(super) auto_zoom_intensity: &'a str,
    pub(super) auto_zoom_motion: &'a str,
}

/// Mirrors the engine's `OpResult<T>` payload (errors ride in-band).
#[derive(Deserialize)]
pub(super) struct StartResp {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

#[derive(Deserialize, Clone)]
pub(super) struct EditorSessionInfo {
    #[serde(default)]
    pub(super) edit_revision: Option<EditorRevisionInfo>,
    pub(super) output_path: String,
    pub(super) project: ProjectManifest,
    pub(super) asset_paths: Vec<EditorAssetPath>,
    #[serde(default)]
    pub(super) source_aspect_ratio: Option<f64>,
    #[serde(default)]
    pub(super) recovery_notice: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Eq)]
pub(super) struct EditorRevisionInfo {
    pub(super) session_id: String,
    pub(super) revision: String,
}

impl EditorSessionInfo {
    pub(super) fn native_session_id(&self) -> Option<String> {
        self.edit_revision.as_ref().map(|token| token.session_id.clone())
    }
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

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(super) struct EditorHistoryState {
    pub(super) can_undo: bool,
    pub(super) can_redo: bool,
    #[serde(default)]
    pub(super) undo: Vec<EditorHistoryItem>,
    #[serde(default)]
    pub(super) redo: Vec<EditorHistoryItem>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct EditorHistoryItem {
    pub(super) label: String,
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
    #[serde(rename = "expectedOutputPath")]
    pub(super) expected_output_path: Option<String>,
    #[serde(rename = "expectedSessionId")]
    pub(super) expected_session_id: Option<String>,
}

#[derive(Serialize)]
pub(super) struct EditorImportAssetsArgs {
    pub(super) kind: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct EditorCreateElementArgs {
    pub(super) kind: String,
    pub(super) timeline_start_ticks: u64,
    pub(super) text: Option<String>,
    pub(super) clip_id: Option<String>,
    pub(super) font_family: Option<String>,
    pub(super) text_size_percent: Option<u16>,
}

#[derive(Serialize)]
pub(super) struct EditorHistoryRestoreArgs {
    pub(super) undo: bool,
    pub(super) steps: usize,
}

#[derive(Serialize)]
pub(super) struct WorkspaceArgs {
    pub(super) editor: bool,
    pub(super) reduced_motion: bool,
}

#[derive(Serialize)]
pub(super) struct EditorExportArgs {
    pub(super) quality: String,
    #[serde(rename = "freeCompatible")]
    pub(super) free_compatible: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(super) struct EditorRecordingEntry {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) thumbnail_path: Option<String>,
    pub(super) duration_s: Option<f64>,
    pub(super) track_count: usize,
    pub(super) size_bytes: u64,
    #[serde(default)]
    pub(super) load_error: Option<String>,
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
    pub(super) source_duration: f64,
    pub(super) volume: f64,
    pub(super) muted: bool,
    pub(super) fade_in: f64,
    pub(super) fade_out: f64,
}

#[derive(Clone, PartialEq)]
pub(super) struct EditorPreviewVideo {
    pub(super) clip_id: String,
    pub(super) source: String,
    pub(super) timeline_start: f64,
    pub(super) timeline_end: f64,
    pub(super) source_start: f64,
    pub(super) source_duration: f64,
    pub(super) duration: f64,
    pub(super) project_duration: f64,
    pub(super) style: String,
    pub(super) position_x_percent: f64,
    pub(super) position_y_percent: f64,
    pub(super) scale: f64,
    pub(super) active: bool,
    pub(super) has_next: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum TimelineClipDragKind {
    Move,
    TrimStart,
    TrimEnd,
}

#[derive(Clone, PartialEq)]
pub(super) struct TimelineClipDrag {
    pub(super) snap_target: Option<u64>,
    pub(super) audio: bool,
    pub(super) original_track_id: Option<String>,
    pub(super) target_track_id: Option<String>,
    pub(super) drop_valid: bool,
    pub(super) clip_id: String,
    pub(super) element_id: String,
    pub(super) pointer_id: i32,
    pub(super) pointer_start_x: f64,
    pub(super) pointer_start_y: f64,
    pub(super) active: bool,
    pub(super) kind: TimelineClipDragKind,
    pub(super) original_start_ticks: u64,
    pub(super) proposed_start_ticks: u64,
    pub(super) original_duration_ticks: u64,
    pub(super) proposed_duration_ticks: u64,
    pub(super) ripple: bool,
    pub(super) committing: bool,
}

impl TimelineClipDrag {
    /// Pointer capture starts on press, but visual drag feedback and edits
    /// start only after intentional movement (in CSS pixels, independent of zoom).
    pub(super) fn activate_at(&mut self, x: f64, y: f64) -> bool {
        if self.active { return true; }
        let dx = x - self.pointer_start_x;
        let dy = y - self.pointer_start_y;
        let distance = if matches!(self.kind, TimelineClipDragKind::Move) && self.original_track_id.is_some() {
            dx.hypot(dy)
        } else { dx.abs() };
        self.active = distance.is_finite() && distance >= 4.0;
        self.active
    }

    pub(super) fn should_commit(&self, commit: bool) -> bool {
        commit && self.active && !self.committing && self.drop_valid
            && (self.target_track_id != self.original_track_id
                || self.proposed_start_ticks != self.original_start_ticks
                || self.proposed_duration_ticks != self.original_duration_ticks)
    }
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
