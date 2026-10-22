#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct AppPreferences {
    theme: String,
    format: String,
    fps: String,
    separate_media: bool,
    live_preview: bool,
    cursor_size_percent: u16,
    auto_zoom_enabled: bool,
    auto_zoom_intensity: String,
    auto_zoom_motion: String,
    countdown_seconds: u64,
    microphone_enabled: bool,
    microphone_device: String,
    microphone_gain: u32,
    voice_processing: String,
    noise_suppression: String,
    system_audio_enabled: bool,
    system_audio_device: String,
    system_audio_gain: u32,
    camera_device: String,
    camera_background: String,
    camera_background_name: String,
    camera_background_path: String,
    camera_background_color: String,
    camera_mirror: bool,
    camera_picture: kelios_project::CameraPicture,
    camera_zoom_percent: u16,
    camera_avatar_enabled: bool,
    camera_avatar_zoom_percent: u16,
    camera_avatar_vertical_percent: i16,
    camera_corner: String,
    camera_shape: CameraShape,
    camera_size_index: usize,
    notifications_enabled: bool,
    minimize_while_recording: bool,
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
            system_audio_enabled: false,
            system_audio_device: String::new(),
            system_audio_gain: 100,
            camera_device: String::new(),
            camera_background: String::from("none"),
            camera_background_name: String::new(),
            camera_background_path: String::new(),
            camera_background_color: String::from("#4d4291"),
            camera_mirror: false,
            camera_picture: Default::default(),
            camera_zoom_percent: 100,
            camera_avatar_enabled: false,
            camera_avatar_zoom_percent: 100,
            camera_avatar_vertical_percent: 0,
            camera_corner: String::from("br"),
            camera_shape: CameraShape::Circle,
            camera_size_index: 1,
            notifications_enabled: true,
            minimize_while_recording: true,
        }
    }
}

fn preferences_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("preferences.json"))
        .map_err(|error| format!("could not resolve the settings directory: {error}"))
}

static PREFERENCES_IO_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn read_preferences(app: &tauri::AppHandle) -> AppPreferences {
    let _guard = PREFERENCES_IO_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let Ok(path) = preferences_path(app) else {
        return AppPreferences::default();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return AppPreferences::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn validate_preferences(mut preferences: AppPreferences) -> Result<AppPreferences, String> {
    if !(100..=300).contains(&preferences.camera_avatar_zoom_percent){return Err("Avatar zoom must be between 100 and 300 percent.".into());}
    if !(-100..=100).contains(&preferences.camera_avatar_vertical_percent){return Err("Avatar vertical position must be between -100 and 100.".into());}
    if !preferences.camera_picture.valid() { return Err("Invalid camera picture adjustment.".into()); }
    if !(100..=300).contains(&preferences.camera_zoom_percent) {return Err("Camera zoom must be between 100 and 300 percent.".into());}
    if kelios_audio::NoiseSuppression::from_id(&preferences.noise_suppression).is_none() {
        return Err("Choose a supported noise suppression model.".into());
    }
    if !(kelios_project::MIN_CURSOR_SIZE_PERCENT..=kelios_project::MAX_CURSOR_SIZE_PERCENT).contains(&preferences.cursor_size_percent) {
        return Err("Cursor size must be between 50% and 200%.".into());
    }
    if !matches!(preferences.theme.as_str(), "system" | "light" | "dark") {
        return Err(String::from("invalid appearance theme"));
    }
    if !matches!(preferences.format.as_str(), "mp4" | "mkv") {
        return Err(String::from("invalid default output format"));
    }
    if !matches!(preferences.fps.as_str(), "auto" | "24" | "30" | "60") {
        return Err(String::from("invalid default frame rate"));
    }
    if !matches!(
        preferences.auto_zoom_intensity.as_str(),
        "subtle" | "balanced" | "close"
    ) {
        return Err(String::from("invalid Auto-Zoom intensity"));
    }
    if !matches!(preferences.auto_zoom_motion.as_str(), "smooth" | "responsive") {
        return Err(String::from("invalid Auto-Zoom motion"));
    }
    if !matches!(preferences.voice_processing.as_str(), "off" | "standard" | "studio") {
        return Err(String::from("invalid voice processing mode"));
    }
    if !matches!(preferences.camera_corner.as_str(), "auto" | "tl" | "tr" | "bl" | "br") {
        return Err(String::from("invalid default camera position"));
    }
    if !matches!(preferences.camera_background.as_str(), "none" | "blur" | "color" | "image") {
        return Err(String::from("invalid camera background"));
    }
    if parse_camera_color(&preferences.camera_background_color).is_none() {
        return Err(String::from("invalid camera background color"));
    }
    preferences.countdown_seconds = preferences.countdown_seconds.min(10);
    preferences.microphone_gain = preferences.microphone_gain.min(200);
    preferences.system_audio_gain = preferences.system_audio_gain.min(200);
    preferences.camera_size_index = preferences.camera_size_index.min(CIRCLE_SIZES.len() - 1);
    Ok(preferences)
}

fn parse_camera_color(value: &str) -> Option<[u8; 3]> {
    let value = value.strip_prefix('#')?;
    if value.len() != 6 {
        return None;
    }
    Some([
        u8::from_str_radix(&value[0..2], 16).ok()?,
        u8::from_str_radix(&value[2..4], 16).ok()?,
        u8::from_str_radix(&value[4..6], 16).ok()?,
    ])
}

#[cfg(test)]
mod camera_preference_tests {
    use super::*;
    #[test]
    fn noise_suppression_defaults_migrates_and_round_trips_supported_models() {
        let defaults: AppPreferences = serde_json::from_str("{\"voice_processing\":\"standard\"}").unwrap();
        assert_eq!(defaults.noise_suppression, "deepfilternet3");
        for backend in ["rnnoise", "deepfilternet3"] {
            let preferences = AppPreferences { noise_suppression: backend.into(), ..defaults.clone() };
            let accepted = validate_preferences(preferences).unwrap();
            let restored: AppPreferences = serde_json::from_slice(&serde_json::to_vec(&accepted).unwrap()).unwrap();
            assert_eq!(restored.noise_suppression, backend);
        }
        assert!(validate_preferences(AppPreferences { noise_suppression: "unknown".into(), ..defaults }).is_err());
    }

    #[test]
    fn cursor_preferences_default_and_reject_invalid_sizes() {
        let defaults: AppPreferences = serde_json::from_str("{}").unwrap();
        assert_eq!(defaults.cursor_size_percent, 100);
        for percent in [50, 100, 150, 200] {
            let preferences = AppPreferences { cursor_size_percent: percent, ..defaults.clone() };
            let accepted = validate_preferences(preferences).unwrap();
            let decoded: AppPreferences = serde_json::from_slice(&serde_json::to_vec(&accepted).unwrap()).unwrap();
            assert_eq!(decoded.cursor_size_percent, percent);
        }
        for percent in [0, 49, 201, u16::MAX] {
            assert!(validate_preferences(AppPreferences { cursor_size_percent: percent, ..defaults.clone() }).is_err());
        }
    }

    #[test]
    fn parses_strict_camera_background_colors() {
        assert_eq!(parse_camera_color("#4d4291"), Some([77, 66, 145]));
        assert_eq!(parse_camera_color("4d4291"), None);
        assert_eq!(parse_camera_color("#xyzxyz"), None);
    }

}

fn write_preferences(app: &tauri::AppHandle, preferences: &AppPreferences) -> Result<(), String> {
    let _guard = PREFERENCES_IO_LOCK.lock().map_err(|_| "Settings storage is unavailable.".to_owned())?;
    let path = preferences_path(app)?;
    let parent = path.parent().ok_or_else(|| String::from("invalid settings path"))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create the settings directory: {error}"))?;
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(preferences)
        .map_err(|error| format!("could not encode settings: {error}"))?;
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create settings: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write settings: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush settings: {error}"))?;
    drop(file);

    let backup = path.with_extension("json.bak");
    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
    if path.exists() {
        std::fs::rename(&path, &backup)
            .map_err(|error| format!("could not stage existing settings: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&temporary, &path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, &path);
        }
        return Err(format!("could not finish saving settings: {error}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_file(backup);
    }
    Ok(())
}

fn apply_preferences(state: &State<AppState>, preferences: &AppPreferences) {
    *state.15.lock().unwrap() = preferences.clone();
    state.6.write().unwrap().picture = preferences.camera_picture;
    state.6.write().unwrap().zoom_percent = preferences.camera_zoom_percent;
    if let Some(avatar)=&state.6.read().unwrap().avatar {avatar.vertical_percent.store(i32::from(preferences.camera_avatar_vertical_percent),Ordering::Release);avatar.zoom_percent.store(preferences.camera_avatar_zoom_percent,Ordering::Release);}
    let mut bubble = state.3.lock().unwrap();
    bubble.shape = preferences.camera_shape;
    bubble.size_index = preferences.camera_size_index;
}

#[tauri::command]
fn get_preferences(app: tauri::AppHandle, state: State<AppState>) -> OpResult<AppPreferences> {
    let preferences = read_preferences(&app);
    apply_preferences(&state, &preferences);
    restore_camera_avatar(&app, &preferences);
    OpResult::ok(preferences)
}

#[tauri::command]
async fn save_preferences(
    preferences: AppPreferences,
    app: tauri::AppHandle,
) -> OpResult<AppPreferences> {
    let access = native_feature_access(&app).await;
    let state = app.state::<AppState>();
    let previous = state.15.lock().unwrap().clone();
    if preferences.cursor_size_percent != previous.cursor_size_percent && preferences.cursor_size_percent != kelios_project::default_cursor_size_percent() {
        if let Err(e) = access.require(feature_policy::Feature::AdvancedCursor) { return OpResult::err(e); }
    }
    if (preferences.camera_shape != previous.camera_shape && preferences.camera_shape != CameraShape::Circle)
        || (preferences.camera_background != "none" && (preferences.camera_background != previous.camera_background
            || preferences.camera_background_path != previous.camera_background_path || preferences.camera_background_color != previous.camera_background_color)) {
        if let Err(e) = access.require(feature_policy::Feature::AdvancedCamera) { return OpResult::err(e); }
    }
    let mut preferences = match validate_preferences(preferences) {
        Ok(preferences) => preferences,
        Err(error) => return OpResult::err(error),
    };
    // These fields are changed through dedicated camera commands by both
    // windows. Stale whole-preference autosaves must not undo a live edit.
    let mut current = state.15.lock().unwrap();
    preserve_live_camera_appearance(&mut preferences, &current);
    if let Err(error) = write_preferences(&app, &preferences) {
        return OpResult::err(error);
    }
    *current = preferences.clone();
    drop(current);
    let mut bubble = state.3.lock().unwrap();
    bubble.shape = preferences.camera_shape;
    bubble.size_index = preferences.camera_size_index;
    OpResult::ok(preferences)
}

fn preserve_live_camera_appearance(target: &mut AppPreferences, current: &AppPreferences) {
    target.camera_picture = current.camera_picture;
    target.camera_zoom_percent = current.camera_zoom_percent;
    target.camera_avatar_enabled = current.camera_avatar_enabled;
    target.camera_avatar_zoom_percent = current.camera_avatar_zoom_percent;
    target.camera_avatar_vertical_percent = current.camera_avatar_vertical_percent;
    target.camera_mirror = current.camera_mirror;
    target.camera_background.clone_from(&current.camera_background);
    target.camera_background_color.clone_from(&current.camera_background_color);
    target.camera_background_path.clone_from(&current.camera_background_path);
    target.camera_background_name.clone_from(&current.camera_background_name);
}
