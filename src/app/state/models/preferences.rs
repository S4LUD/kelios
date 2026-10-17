use super::*;

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(in crate::app) struct AppPreferences {
    pub(in crate::app) cursor_size_percent: u16,
    pub(in crate::app) theme: String,
    pub(in crate::app) format: String,
    pub(in crate::app) fps: String,
    pub(in crate::app) separate_media: bool,
    pub(in crate::app) live_preview: bool,
    pub(in crate::app) auto_zoom_enabled: bool,
    pub(in crate::app) auto_zoom_intensity: String,
    pub(in crate::app) auto_zoom_motion: String,
    pub(in crate::app) countdown_seconds: u64,
    pub(in crate::app) microphone_enabled: bool,
    pub(in crate::app) microphone_device: String,
    pub(in crate::app) microphone_gain: u32,
    pub(in crate::app) voice_processing: String,
    pub(in crate::app) noise_suppression: String,
    pub(in crate::app) system_audio_enabled: bool,
    pub(in crate::app) system_audio_device: String,
    pub(in crate::app) system_audio_gain: u32,
    pub(in crate::app) camera_device: String,
    pub(in crate::app) camera_background: String,
    pub(in crate::app) camera_background_name: String,
    pub(in crate::app) camera_background_path: String,
    pub(in crate::app) camera_background_color: String,
    pub(in crate::app) camera_mirror: bool,
    pub(in crate::app) camera_corner: String,
    pub(in crate::app) camera_shape: String,
    pub(in crate::app) camera_size_index: usize,
    pub(in crate::app) notifications_enabled: bool,
    pub(in crate::app) minimize_while_recording: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            theme: String::from("dark"),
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
pub(in crate::app) struct PreferencesResp {
    pub(in crate::app) ok: bool,
    pub(in crate::app) data: Option<AppPreferences>,
    pub(in crate::app) error: Option<String>,
}

#[derive(Serialize)]
pub(in crate::app) struct PreferencesArgs {
    pub(in crate::app) preferences: AppPreferences,
}
