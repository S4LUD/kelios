use super::*;

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(in crate::app) struct StatusInfo {
    #[serde(default)]
    pub(in crate::app) starting: bool,
    #[serde(default)]
    pub(in crate::app) saving: bool,
    pub(in crate::app) recording: bool,
    #[serde(default)]
    pub(in crate::app) paused: bool,
    #[serde(default)]
    pub(in crate::app) smart_zoom_enabled: bool,
    #[serde(default)]
    pub(in crate::app) mic_enabled: bool,
    #[serde(default)]
    pub(in crate::app) mic_muted: bool,
    #[serde(default)]
    pub(in crate::app) mic_level: f32,
    #[serde(default)]
    pub(in crate::app) mic_device: String,
    pub(in crate::app) camera_available: bool,
    #[serde(default)]
    pub(in crate::app) camera_enabled: bool,
    #[serde(default)]
    pub(in crate::app) camera_device: String,
    #[serde(default)]
    pub(in crate::app) camera_background: String,
    #[serde(default = "default_camera_background_color")]
    pub(in crate::app) camera_background_color: String,
    #[serde(default)]
    pub(in crate::app) camera_mirror: bool,
    #[serde(default)]
    pub(in crate::app) camera_picture: kelios_project::CameraPicture,
    #[serde(default = "default_camera_zoom_percent")]
    pub(in crate::app) camera_zoom_percent: u16,
    #[serde(default)]
    pub(in crate::app) live_preview: bool,
    #[serde(default)]
    pub(in crate::app) annotation_active: bool,
    #[serde(default)]
    pub(in crate::app) annotations_visible: bool,
    pub(in crate::app) fps: u32,
    pub(in crate::app) elapsed_ms: u64,
    pub(in crate::app) frames_captured: u64,
    pub(in crate::app) frames_encoded: u64,
    pub(in crate::app) frames_dropped: u64,
    pub(in crate::app) zoom_active: bool,
    pub(in crate::app) zoom_scale: f32,
    pub(in crate::app) zoom_preset: String,
    #[serde(default)]
    pub(in crate::app) error: Option<String>,
    #[serde(default)]
    pub(in crate::app) warning: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct RecordingMicMuteArgs {
    pub(in crate::app) muted: bool,
}

#[cfg(test)]
mod status_tests {
    use super::*;

    #[test]
    fn startup_status_is_decoded_and_older_status_payloads_remain_compatible() {
        let mut payload = serde_json::json!({
            "recording": false, "camera_available": false, "fps": 0,
            "elapsed_ms": 0, "frames_captured": 0, "frames_encoded": 0,
            "frames_dropped": 0, "zoom_active": false, "zoom_scale": 1.0,
            "zoom_preset": "-"
        });
        let previous: StatusInfo = serde_json::from_value(payload.clone()).unwrap();
        assert!(!previous.starting);
        assert!(!previous.saving);
        assert!(!previous.smart_zoom_enabled);
        payload["starting"] = true.into();
        payload["saving"] = false.into();
        payload["smart_zoom_enabled"] = true.into();
        let startup: StatusInfo = serde_json::from_value(payload).unwrap();
        assert!(startup.starting);
        assert!(!startup.saving);
        assert!(startup.smart_zoom_enabled);
        assert!(!startup.recording);
    }
}

#[derive(Serialize)]
pub(in crate::app) struct RecordingToggleArgs {
    pub(in crate::app) enabled: bool,
}

#[derive(Serialize)]
pub(in crate::app) struct RecordingMenuArgs {
    pub(in crate::app) menu: Option<String>,
    pub(in crate::app) anchor_x: Option<f64>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub(in crate::app) struct RecordingDone {
    #[serde(default)]
    pub(in crate::app) audio_processing_warning: Option<String>,
    pub(in crate::app) output_path: String,
    pub(in crate::app) format: String,
    pub(in crate::app) fps: u32,
    pub(in crate::app) duration_s: f64,
    #[serde(default)]
    pub(in crate::app) audio: bool,
    #[serde(default)]
    pub(in crate::app) separate_media: bool,
    #[serde(default)]
    pub(in crate::app) track_count: usize,
}

#[derive(Deserialize, Clone, Default, PartialEq, Eq)]
pub(in crate::app) struct AudioDevice {
    #[serde(default)]
    pub(in crate::app) id: String,
    #[serde(default)]
    pub(in crate::app) name: String,
}

#[derive(Deserialize, Clone, Default, PartialEq, Eq)]
pub(in crate::app) struct AudioDeviceLists {
    pub(in crate::app) outputs: Vec<AudioDevice>,
    pub(in crate::app) inputs: Vec<AudioDevice>,
}

#[derive(Deserialize, Clone, Default)]
pub(in crate::app) struct CameraDevice {
    #[serde(default)]
    pub(in crate::app) id: String,
    #[serde(default)]
    pub(in crate::app) name: String,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub(in crate::app) struct CaptureTargetInfo {
    #[serde(default)]
    pub(in crate::app) id: String,
    #[serde(default)]
    pub(in crate::app) name: String,
    #[serde(default)]
    pub(in crate::app) kind: String,
    #[serde(default)]
    pub(in crate::app) width: u32,
    #[serde(default)]
    pub(in crate::app) height: u32,
    #[serde(default)]
    pub(in crate::app) primary: bool,
}

/// Optional device selector for the media commands.
#[derive(Serialize)]
pub(in crate::app) struct DeviceArgs {
    pub(in crate::app) device: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct CameraBackgroundArgs {
    pub(in crate::app) kind: String,
    pub(in crate::app) path: Option<String>,
    pub(in crate::app) color: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct RecordingMenuSizeArgs {
    pub(in crate::app) height: f64,
}

#[derive(Deserialize)]
pub(in crate::app) struct BackgroundChoiceResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<BackgroundChoice>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Deserialize)]
pub(in crate::app) struct BackgroundChoice {
    pub(in crate::app) name: String,
    pub(in crate::app) path: String,
}

#[derive(Serialize)]
pub(in crate::app) struct MeterArgs {
    pub(in crate::app) enabled: bool,
    pub(in crate::app) device: Option<String>,
    pub(in crate::app) gain: f32,
}

#[derive(Serialize)]
pub(in crate::app) struct CornerArgs {
    pub(in crate::app) corner: String,
}

#[derive(Serialize)]
pub(in crate::app) struct BubbleResizeArgs {
    pub(in crate::app) delta: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct BubbleAppearanceArgs {
    pub(in crate::app) shape: String,
    pub(in crate::app) size_index: usize,
}

#[derive(Deserialize)]
pub(in crate::app) struct BubbleAppearance {
    pub(in crate::app) shape: String,
    #[serde(default)]
    pub(in crate::app) size_index: usize,
}

#[derive(Deserialize)]
pub(in crate::app) struct BubbleAppearanceResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<BubbleAppearance>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct StartArgs<'a> {
    pub(in crate::app) format: &'a str,
    pub(in crate::app) fps: &'a str,
    pub(in crate::app) capture_target: Option<String>,
    pub(in crate::app) capture_region: Option<CaptureRegionSelection>,
    pub(in crate::app) mic: bool,
    pub(in crate::app) system: bool,
    pub(in crate::app) mic_device: Option<String>,
    pub(in crate::app) system_device: Option<String>,
    pub(in crate::app) camera_device: Option<String>,
    pub(in crate::app) mic_gain: f32,
    pub(in crate::app) system_gain: f32,
    pub(in crate::app) voice_processing: &'a str,
    pub(in crate::app) noise_suppression: &'a str,
    pub(in crate::app) corner: String,
    pub(in crate::app) separate_media: bool,
    pub(in crate::app) live_preview: bool,
    pub(in crate::app) auto_zoom_enabled: bool,
    pub(in crate::app) auto_zoom_intensity: &'a str,
    pub(in crate::app) auto_zoom_motion: &'a str,
}

/// Mirrors the engine's `OpResult<T>` payload (errors ride in-band).
#[derive(Deserialize)]
pub(in crate::app) struct StartResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::app) struct CountdownOverlayArgs {
    pub(in crate::app) value: u64,
}

#[derive(Deserialize)]
pub(in crate::app) struct CountdownState {
    pub(in crate::app) value: u64,
    pub(in crate::app) skipped: bool,
}

fn default_camera_background_color() -> String {
    String::from("#4d4291")
}

fn default_camera_zoom_percent()->u16 {100}
