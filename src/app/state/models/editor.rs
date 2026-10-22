use super::*;

#[derive(Deserialize, Clone)]
pub(in crate::app) struct EditorSessionInfo {
    #[serde(default)]
    pub(in crate::app) edit_revision: Option<EditorRevisionInfo>,
    pub(in crate::app) output_path: String,
    pub(in crate::app) project: ProjectManifest,
    pub(in crate::app) asset_paths: Vec<EditorAssetPath>,
    #[serde(default)]
    pub(in crate::app) source_aspect_ratio: Option<f64>,
    #[serde(default)]
    pub(in crate::app) recovery_notice: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq, Eq)]
pub(in crate::app) struct EditorRevisionInfo {
    pub(in crate::app) session_id: String,
    pub(in crate::app) revision: String,
}

impl EditorSessionInfo {
    pub(in crate::app) fn native_session_id(&self) -> Option<String> {
        self.edit_revision
            .as_ref()
            .map(|token| token.session_id.clone())
    }
}

#[derive(Deserialize, Clone, PartialEq)]
pub(in crate::app) struct EditorAssetPath {
    pub(in crate::app) asset_id: String,
    pub(in crate::app) path: String,
    #[serde(default)]
    pub(in crate::app) thumbnail_path: Option<String>,
}

#[derive(Deserialize)]
pub(in crate::app) struct EditorEditResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<EditorEditResult>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Deserialize)]
pub(in crate::app) struct EditorEditResult {
    pub(in crate::app) project: ProjectManifest,
    pub(in crate::app) can_undo: bool,
    pub(in crate::app) can_redo: bool,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(in crate::app) struct EditorHistoryState {
    pub(in crate::app) can_undo: bool,
    pub(in crate::app) can_redo: bool,
    #[serde(default)]
    pub(in crate::app) undo: Vec<EditorHistoryItem>,
    #[serde(default)]
    pub(in crate::app) redo: Vec<EditorHistoryItem>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(in crate::app) struct EditorHistoryItem {
    pub(in crate::app) label: String,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(in crate::app) struct EditorExportStatus {
    pub(in crate::app) state: String,
    pub(in crate::app) progress_milli: u64,
    pub(in crate::app) destination: Option<String>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Deserialize)]
pub(in crate::app) struct EditorExportResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<EditorExportStatus>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct EditorEditArgs {
    pub(in crate::app) operation: EditOperation,
    #[serde(rename = "expectedOutputPath")]
    pub(in crate::app) expected_output_path: Option<String>,
    #[serde(rename = "expectedSessionId")]
    pub(in crate::app) expected_session_id: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct EditorImportAssetsArgs {
    pub(in crate::app) kind: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct EditorCreateElementArgs {
    pub(in crate::app) expected_revision: EditorRevisionInfo,
    pub(in crate::app) kind: String,
    pub(in crate::app) timeline_start_ticks: u64,
    pub(in crate::app) text: Option<String>,
    pub(in crate::app) clip_id: Option<String>,
    pub(in crate::app) font_family: Option<String>,
    pub(in crate::app) text_size_percent: Option<u16>,
    pub(in crate::app) text_style: Option<kelios_project::ElementTextStyle>,
}

#[derive(Serialize)]
pub(in crate::app) struct EditorHistoryRestoreArgs {
    pub(in crate::app) undo: bool,
    pub(in crate::app) steps: usize,
}

#[derive(Serialize)]
pub(in crate::app) struct EditorExportArgs {
    pub(in crate::app) quality: String,
    #[serde(rename = "freeCompatible")]
    pub(in crate::app) free_compatible: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(in crate::app) struct EditorRecordingEntry {
    pub(in crate::app) path: String,
    pub(in crate::app) name: String,
    pub(in crate::app) thumbnail_path: Option<String>,
    pub(in crate::app) duration_s: Option<f64>,
    pub(in crate::app) track_count: usize,
    pub(in crate::app) size_bytes: u64,
    #[serde(default)]
    pub(in crate::app) load_error: Option<String>,
}

#[derive(Clone, PartialEq)]
pub(in crate::app) struct PendingRecordingDeletion {
    pub(in crate::app) path: String,
    pub(in crate::app) name: String,
}

#[derive(Deserialize)]
pub(in crate::app) struct EditorRecordingListResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<Vec<EditorRecordingEntry>>,
    pub(in crate::app) error: Option<String>,
}
