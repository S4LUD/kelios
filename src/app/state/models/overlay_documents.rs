use super::*;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AnnotationSceneArgs {
    pub(in crate::app) scene: AnnotationScene,
    pub(in crate::app) committed: bool,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct TeleprompterDocument {
    pub(in crate::app) script: String,
    pub(in crate::app) speed: f64,
    pub(in crate::app) font_size: u32,
    pub(in crate::app) line_height: f64,
    pub(in crate::app) opacity: u32,
    pub(in crate::app) alignment: String,
    pub(in crate::app) mirrored: bool,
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
pub(in crate::app) struct TeleprompterSnapshot {
    pub(in crate::app) document: TeleprompterDocument,
    pub(in crate::app) visible: bool,
    pub(in crate::app) playing: bool,
    pub(in crate::app) revision: u64,
    pub(in crate::app) reset_revision: u64,
}

#[derive(Deserialize)]
pub(in crate::app) struct TeleprompterResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<TeleprompterSnapshot>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct TeleprompterSaveArgs {
    pub(in crate::app) document: TeleprompterDocument,
}

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::app) struct NotesDocument {
    pub(in crate::app) text: String,
    pub(in crate::app) font_size: u32,
    pub(in crate::app) opacity: u32,
}

impl Default for NotesDocument {
    fn default() -> Self {
        Self {
            text: String::new(),
            font_size: 20,
            opacity: 85,
        }
    }
}

#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct NotesSnapshot {
    pub(in crate::app) document: NotesDocument,
    pub(in crate::app) visible: bool,
    pub(in crate::app) revision: u64,
}

#[derive(Deserialize)]
pub(in crate::app) struct NotesSaveResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<NotesSnapshot>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct NotesSaveArgs {
    pub(in crate::app) document: NotesDocument,
}

#[derive(Serialize)]
pub(in crate::app) struct TeleprompterPlayingArgs {
    pub(in crate::app) playing: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct TeleprompterStateArgs {
    pub(in crate::app) after_revision: Option<u64>,
}
