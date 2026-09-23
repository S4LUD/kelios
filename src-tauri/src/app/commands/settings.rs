#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct AppPreferences {
    theme: String,
    format: String,
    fps: String,
    separate_media: bool,
    live_preview: bool,
    countdown_seconds: u64,
    microphone_enabled: bool,
    microphone_device: String,
    microphone_gain: u32,
    voice_processing: String,
    system_audio_enabled: bool,
    system_audio_device: String,
    system_audio_gain: u32,
    camera_device: String,
    camera_background: String,
    camera_background_name: String,
    camera_background_path: String,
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
            countdown_seconds: 3,
            microphone_enabled: false,
            microphone_device: String::new(),
            microphone_gain: 100,
            voice_processing: String::from("standard"),
            system_audio_enabled: false,
            system_audio_device: String::new(),
            system_audio_gain: 100,
            camera_device: String::new(),
            camera_background: String::from("none"),
            camera_background_name: String::new(),
            camera_background_path: String::new(),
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

fn read_preferences(app: &tauri::AppHandle) -> AppPreferences {
    let Ok(path) = preferences_path(app) else {
        return AppPreferences::default();
    };
    let Ok(bytes) = std::fs::read(path) else {
        return AppPreferences::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn validate_preferences(mut preferences: AppPreferences) -> Result<AppPreferences, String> {
    if !matches!(preferences.theme.as_str(), "system" | "light" | "dark") {
        return Err(String::from("invalid appearance theme"));
    }
    if !matches!(preferences.format.as_str(), "mp4" | "mkv") {
        return Err(String::from("invalid default output format"));
    }
    if !matches!(preferences.fps.as_str(), "auto" | "24" | "30" | "60") {
        return Err(String::from("invalid default frame rate"));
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
    preferences.countdown_seconds = preferences.countdown_seconds.min(10);
    preferences.microphone_gain = preferences.microphone_gain.min(200);
    preferences.system_audio_gain = preferences.system_audio_gain.min(200);
    preferences.camera_size_index = preferences.camera_size_index.min(CIRCLE_SIZES.len() - 1);
    Ok(preferences)
}

fn write_preferences(app: &tauri::AppHandle, preferences: &AppPreferences) -> Result<(), String> {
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
    let mut bubble = state.3.lock().unwrap();
    bubble.shape = preferences.camera_shape;
    bubble.size_index = preferences.camera_size_index;
}

#[tauri::command]
fn get_preferences(app: tauri::AppHandle, state: State<AppState>) -> OpResult<AppPreferences> {
    let preferences = read_preferences(&app);
    apply_preferences(&state, &preferences);
    OpResult::ok(preferences)
}

#[tauri::command]
fn save_preferences(
    preferences: AppPreferences,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<AppPreferences> {
    let preferences = match validate_preferences(preferences) {
        Ok(preferences) => preferences,
        Err(error) => return OpResult::err(error),
    };
    if let Err(error) = write_preferences(&app, &preferences) {
        return OpResult::err(error);
    }
    apply_preferences(&state, &preferences);
    OpResult::ok(preferences)
}
