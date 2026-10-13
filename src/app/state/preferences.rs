use super::*;
#[path = "preference_autosave.rs"]
mod preference_autosave;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct PreferenceSignals {
    pub(super) autosave_status: Signal<String>,
    pub(super) autosave_error: Signal<String>,
    pub(super) autosave_saved: Signal<Option<AppPreferences>>,
    pub(super) theme: Signal<String>,
    pub(super) format: Signal<String>,
    pub(super) fps: Signal<String>,
    pub(super) separate_media: Signal<bool>,
    pub(super) live_preview: Signal<bool>,
    pub(super) cursor_size_percent: Signal<u16>,
    pub(super) auto_zoom_enabled: Signal<bool>,
    pub(super) auto_zoom_intensity: Signal<String>,
    pub(super) auto_zoom_motion: Signal<String>,
    pub(super) countdown_seconds: Signal<u64>,
    pub(super) mic: Signal<bool>,
    pub(super) mic_device: Signal<String>,
    pub(super) mic_gain: Signal<u32>,
    pub(super) voice_processing: Signal<String>,
    pub(super) noise_suppression: Signal<String>,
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
        self.cursor_size_percent.set(preferences.cursor_size_percent);
        self.auto_zoom_enabled.set(preferences.auto_zoom_enabled);
        self.auto_zoom_intensity
            .set(preferences.auto_zoom_intensity);
        self.auto_zoom_motion.set(preferences.auto_zoom_motion);
        self.countdown_seconds.set(preferences.countdown_seconds);
        self.mic.set(preferences.microphone_enabled);
        self.mic_device.set(preferences.microphone_device);
        self.mic_gain.set(preferences.microphone_gain);
        self.voice_processing.set(preferences.voice_processing);
        self.noise_suppression.set(preferences.noise_suppression);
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
            // Peeks deliberately keep the single long-lived save task from
            // restarting or being cancelled when a setting changes.
            theme: self.theme.peek().clone(),
            format: self.format.peek().clone(),
            fps: self.fps.peek().clone(),
            separate_media: *self.separate_media.peek() || *self.auto_zoom_enabled.peek(),
            live_preview: *self.live_preview.peek(),
            cursor_size_percent: *self.cursor_size_percent.peek(),
            auto_zoom_enabled: *self.auto_zoom_enabled.peek(),
            auto_zoom_intensity: self.auto_zoom_intensity.peek().clone(),
            auto_zoom_motion: self.auto_zoom_motion.peek().clone(),
            countdown_seconds: *self.countdown_seconds.peek(),
            microphone_enabled: *self.mic.peek(),
            microphone_device: self.mic_device.peek().clone(),
            microphone_gain: *self.mic_gain.peek(),
            voice_processing: self.voice_processing.peek().clone(),
            noise_suppression: self.noise_suppression.peek().clone(),
            system_audio_enabled: *self.system.peek(),
            system_audio_device: self.system_device.peek().clone(),
            system_audio_gain: *self.system_gain.peek(),
            camera_device: self.camera.peek().clone(),
            camera_background: self.camera_background.peek().clone(),
            camera_background_name: self.camera_background_name.peek().clone(),
            camera_background_path: self.camera_background_path.peek().clone(),
            camera_background_color: self.camera_background_color.peek().clone(),
            camera_mirror: *self.camera_mirror.peek(),
            camera_corner: self.camera_corner.peek().clone(),
            camera_shape: self.camera_shape.peek().clone(),
            camera_size_index: *self.camera_size_index.peek(),
            notifications_enabled: *self.notifications.peek(),
            minimize_while_recording: *self.minimize.peek(),
        }
    }
}

#[component]
pub(super) fn PreferencesLoader(state: PreferenceSignals, error: Signal<String>) -> Element {
    use_future(move || async move {
        let mut state = state;
        if !load_preferences(state, error).await {
            state.autosave_status.set("error".into());
            state.autosave_error.set("Could not load settings. Reopen Kelios before changing them.".into());
            return;
        }
        let mut queue = preference_autosave::AutosaveQueue::new(state.snapshot());
        state.autosave_saved.set(Some(queue.saved.clone()));
        loop {
            sleep_ms(50).await;
            queue.observe(state.snapshot());
            if let Some(submitted) = queue.take_due() {
                state.autosave_status.set("saving".into());
                let result = persist_preferences(submitted.clone()).await;
                // An edit or revert made while awaiting IPC must survive its
                // older response. Never apply an obsolete snapshot to the UI.
                queue.observe(state.snapshot());
                match result {
                    Ok(accepted) => {
                        if state.snapshot() == submitted { state.apply(accepted.clone()); }
                        queue.complete(submitted, Some(accepted));
                        state.autosave_saved.set(Some(queue.saved.clone()));
                        state.autosave_error.set(String::new());
                    }
                    Err(message) => {
                        queue.complete(submitted, None);
                        state.autosave_error.set(message);
                    }
                }
            }
            if state.autosave_status.peek().as_str() != queue.status() {
                state.autosave_status.set(queue.status().into());
            }
        }
    });
    rsx! {}
}

pub(super) async fn load_preferences(state: PreferenceSignals, mut error: Signal<String>) -> bool {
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
            true
        }
        Ok(response) => {
            error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not load settings.")),
            );
            false
        }
        Err(_) => {
            error.set(String::from("Unexpected settings response."));
            false
        }
    }
}

async fn persist_preferences(preferences: AppPreferences) -> Result<AppPreferences, String> {
    let args = serde_wasm_bindgen::to_value(&PreferencesArgs {
        preferences,
    })
    .map_err(|_| String::from("Could not prepare settings."))?;
    match serde_wasm_bindgen::from_value::<PreferencesResp>(invoke("save_preferences", args).await)
    {
        Ok(PreferencesResp { ok: true, data: Some(accepted), .. }) => Ok(accepted),
        Ok(response) => Err(response.error.unwrap_or_else(|| "Could not save settings.".into())),
        Err(_) => Err("Unexpected settings response.".into()),
    }
}

pub(super) async fn flush_preferences(mut state: PreferenceSignals) -> bool {
    for _ in 0..120 {
        if state.autosave_saved.peek().as_ref() == Some(&state.snapshot()) { return true; }
        if state.autosave_status.peek().as_str() == "error" { return false; }
        sleep_ms(50).await;
    }
    state.autosave_status.set("error".into());
    state.autosave_error.set("Settings are taking too long to save. Please try again.".into());
    false
}
