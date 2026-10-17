use super::*;

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CaptureRegionSelection {
    pub(in crate::app) display_id: String,
    pub(in crate::app) x: u32,
    pub(in crate::app) y: u32,
    pub(in crate::app) width: u32,
    pub(in crate::app) height: u32,
}

#[derive(Deserialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AreaPickerRequest {
    pub(in crate::app) active: bool,
    pub(in crate::app) request_id: u64,
    pub(in crate::app) display_width: u32,
    pub(in crate::app) display_height: u32,
    pub(in crate::app) initial_selection: Option<CaptureRegionSelection>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AreaPickerPoll {
    pub(in crate::app) completed: bool,
    pub(in crate::app) request_id: u64,
    pub(in crate::app) selection: Option<CaptureRegionSelection>,
}

#[derive(Deserialize)]
pub(in crate::app) struct AreaPickerStartResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<u64>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct AreaPickerRect {
    pub(in crate::app) left: f64,
    pub(in crate::app) top: f64,
    pub(in crate::app) width: f64,
    pub(in crate::app) height: f64,
    pub(in crate::app) viewport_width: f64,
    pub(in crate::app) viewport_height: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CompleteAreaPickerArgs {
    pub(in crate::app) request_id: u64,
    pub(in crate::app) rect: Option<AreaPickerRect>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BeginAreaPickerArgs {
    pub(in crate::app) display_id: Option<String>,
    pub(in crate::app) initial_region: Option<CaptureRegionSelection>,
}

#[derive(Serialize)]
pub(in crate::app) struct CapturePreviewStartArgs {
    pub(in crate::app) ids: Vec<String>,
}
