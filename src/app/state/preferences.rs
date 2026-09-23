use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct PreferenceSignals {
    pub(super) theme: Signal<String>,
    pub(super) format: Signal<String>,
    pub(super) fps: Signal<String>,
    pub(super) separate_media: Signal<bool>,
    pub(super) live_preview: Signal<bool>,
    pub(super) auto_zoom_enabled: Signal<bool>,
    pub(super) auto_zoom_intensity: Signal<String>,
    pub(super) auto_zoom_motion: Signal<String>,
    pub(super) countdown_seconds: Signal<u64>,
    pub(super) mic: Signal<bool>,
    pub(super) mic_device: Signal<String>,
    pub(super) mic_gain: Signal<u32>,
    pub(super) voice_processing: Signal<String>,
    pub(super) system: Signal<bool>,
    pub(super) system_device: Signal<String>,
    pub(super) system_gain: Signal<u32>,
    pub(super) camera: Signal<String>,
    pub(super) camera_background: Signal<String>,
    pub(super) camera_background_name: Signal<String>,
    pub(super) camera_background_path: Signal<String>,
    pub(super) camera_background_color: Signal<String>,
    pub(super) camera_mirror: Signal<bool>,
    pub(super) camera_corner: Signal<String>,
    pub(super) camera_shape: Signal<String>,
    pub(super) camera_size_index: Signal<usize>,
    pub(super) notifications: Signal<bool>,
    pub(super) minimize: Signal<bool>,
}

impl PreferenceSignals {
    fn apply(mut self, preferences: AppPreferences) {
        // Theme changes apply immediately, independently of the explicit
        // save action used by the remaining recording preferences.
        let theme = stored_theme_preference_override().unwrap_or(preferences.theme);
        apply_theme_preference(&theme, true);
        self.theme.set(theme);
        self.format.set(preferences.format);
        self.fps.set(preferences.fps);
        self.separate_media
            .set(preferences.separate_media || preferences.auto_zoom_enabled);
        self.live_preview.set(preferences.live_preview);
        self.auto_zoom_enabled.set(preferences.auto_zoom_enabled);
        self.auto_zoom_intensity
            .set(preferences.auto_zoom_intensity);
        self.auto_zoom_motion.set(preferences.auto_zoom_motion);
        self.countdown_seconds.set(preferences.countdown_seconds);
        self.mic.set(preferences.microphone_enabled);
        self.mic_device.set(preferences.microphone_device);
        self.mic_gain.set(preferences.microphone_gain);
        self.voice_processing.set(preferences.voice_processing);
        self.system.set(preferences.system_audio_enabled);
        self.system_device.set(preferences.system_audio_device);
        self.system_gain.set(preferences.system_audio_gain);
        self.camera.set(preferences.camera_device);
        self.camera_background.set(preferences.camera_background);
        self.camera_background_name
            .set(preferences.camera_background_name);
        self.camera_background_path
            .set(preferences.camera_background_path);
        self.camera_background_color
            .set(preferences.camera_background_color);
        self.camera_mirror.set(preferences.camera_mirror);
        self.camera_corner.set(preferences.camera_corner);
        self.camera_shape.set(preferences.camera_shape);
        self.camera_size_index
            .set(preferences.camera_size_index.min(2));
        self.notifications.set(preferences.notifications_enabled);
        self.minimize.set(preferences.minimize_while_recording);
    }

    fn snapshot(self) -> AppPreferences {
        AppPreferences {
            theme: self.theme.read().clone(),
            format: self.format.read().clone(),
            fps: self.fps.read().clone(),
            separate_media: *self.separate_media.read() || *self.auto_zoom_enabled.read(),
            live_preview: *self.live_preview.read(),
            auto_zoom_enabled: *self.auto_zoom_enabled.read(),
            auto_zoom_intensity: self.auto_zoom_intensity.read().clone(),
            auto_zoom_motion: self.auto_zoom_motion.read().clone(),
            countdown_seconds: *self.countdown_seconds.read(),
            microphone_enabled: *self.mic.read(),
            microphone_device: self.mic_device.read().clone(),
            microphone_gain: *self.mic_gain.read(),
            voice_processing: self.voice_processing.read().clone(),
            system_audio_enabled: *self.system.read(),
            system_audio_device: self.system_device.read().clone(),
            system_audio_gain: *self.system_gain.read(),
            camera_device: self.camera.read().clone(),
            camera_background: self.camera_background.read().clone(),
            camera_background_name: self.camera_background_name.read().clone(),
            camera_background_path: self.camera_background_path.read().clone(),
            camera_background_color: self.camera_background_color.read().clone(),
            camera_mirror: *self.camera_mirror.read(),
            camera_corner: self.camera_corner.read().clone(),
            camera_shape: self.camera_shape.read().clone(),
            camera_size_index: *self.camera_size_index.read(),
            notifications_enabled: *self.notifications.read(),
            minimize_while_recording: *self.minimize.read(),
        }
    }
}

#[component]
pub(super) fn PreferencesLoader(state: PreferenceSignals, error: Signal<String>) -> Element {
    use_future(move || load_preferences(state, error));
    rsx! {}
}

pub(super) async fn load_preferences(state: PreferenceSignals, mut error: Signal<String>) {
    let response = serde_wasm_bindgen::from_value::<PreferencesResp>(
        invoke("get_preferences", JsValue::UNDEFINED).await,
    );
    match response {
        Ok(PreferencesResp {
            ok: true,
            data: Some(preferences),
            ..
        }) => {
            let background = preferences.camera_background.clone();
            let background_path = preferences.camera_background_path.clone();
            let background_color = preferences.camera_background_color.clone();
            let camera_mirror = preferences.camera_mirror;
            state.apply(preferences);
            let args = serde_wasm_bindgen::to_value(&CameraBackgroundArgs {
                kind: background.clone(),
                path: (background == "image").then_some(background_path),
                color: (background == "color").then_some(background_color),
            })
            .unwrap();
            let _ = invoke("set_camera_background", args).await;
            let args = serde_wasm_bindgen::to_value(&RecordingToggleArgs {
                enabled: camera_mirror,
            })
            .unwrap();
            let _ = invoke("set_camera_mirror", args).await;
        }
        Ok(response) => {
            error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not load settings.")),
            );
        }
        Err(_) => {
            error.set(String::from("Unexpected settings response."));
        }
    }
}

pub(super) async fn persist_preferences(
    state: PreferenceSignals,
    mut message: Signal<String>,
    mut error: Signal<String>,
) {
    message.set(String::new());
    error.set(String::new());
    let theme = state.theme.read().clone();
    let args = serde_wasm_bindgen::to_value(&PreferencesArgs {
        preferences: state.snapshot(),
    })
    .unwrap();
    match serde_wasm_bindgen::from_value::<PreferencesResp>(invoke("save_preferences", args).await)
    {
        Ok(PreferencesResp { ok: true, .. }) => {
            apply_theme_preference(&theme, true);
            message.set(String::from("Settings saved"));
        }
        Ok(response) => {
            apply_theme_preference(&stored_theme_preference(), false);
            error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not save settings.")),
            );
        }
        Err(_) => {
            apply_theme_preference(&stored_theme_preference(), false);
            error.set(String::from("Unexpected settings response."));
        }
    }
}
