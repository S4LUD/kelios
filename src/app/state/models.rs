use super::*;

#[path = "models/capture_area.rs"]
mod capture_area;
#[path = "models/editor.rs"]
mod editor;
#[path = "models/overlay_documents.rs"]
mod overlay_documents;
#[path = "models/preferences.rs"]
mod preferences;
#[path = "models/recording.rs"]
mod recording;
#[path = "models/timeline.rs"]
mod timeline;

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::recording::{
    AudioDevice, AudioDeviceLists, BackgroundChoice, BackgroundChoiceResp, BubbleAppearance,
    BubbleAppearanceArgs, BubbleAppearanceResp, BubbleResizeArgs, CameraBackgroundArgs,
    CameraDevice, CaptureTargetInfo, CornerArgs, CountdownOverlayArgs, CountdownState, DeviceArgs,
    MeterArgs, RecordingDone, RecordingMenuArgs, RecordingMenuSizeArgs, RecordingMicMuteArgs,
    RecordingToggleArgs, StartArgs, StartResp, StatusInfo,
};

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::preferences::{AppPreferences, PreferencesArgs, PreferencesResp};

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::overlay_documents::{
    AnnotationSceneArgs, NotesDocument, NotesSaveArgs, NotesSaveResp, NotesSnapshot,
    TeleprompterDocument, TeleprompterPlayingArgs, TeleprompterResp, TeleprompterSaveArgs,
    TeleprompterSnapshot, TeleprompterStateArgs,
};

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::capture_area::{
    AreaPickerPoll, AreaPickerRect, AreaPickerRequest, AreaPickerStartResp, BeginAreaPickerArgs,
    CapturePreviewStartArgs, CaptureRegionSelection, CompleteAreaPickerArgs,
};

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::editor::{
    EditorAssetPath, EditorCreateElementArgs, EditorEditArgs, EditorEditResp, EditorEditResult,
    EditorExportArgs, EditorExportResp, EditorExportStatus, EditorHistoryItem,
    EditorHistoryRestoreArgs, EditorHistoryState, EditorImportAssetsArgs, EditorRecordingEntry,
    EditorRecordingListResp, EditorRevisionInfo, EditorSessionInfo, PendingRecordingDeletion,
};

// Keep the existing model paths, including types inferred by consumers.
#[allow(unused_imports)]
pub(super) use self::timeline::{
    EditorPreviewAudio, EditorPreviewVideo, TimelineClipDrag, TimelineClipDragKind,
};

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

#[derive(Serialize)]
pub(super) struct DeleteConfirmationArgs {
    pub(super) open: bool,
}

#[derive(Deserialize)]
pub(super) struct StringResp {
    pub(super) ok: bool,
    pub(super) error: Option<String>,
}

#[derive(Serialize)]
pub(super) struct WorkspaceArgs {
    pub(super) editor: bool,
    pub(super) reduced_motion: bool,
}
