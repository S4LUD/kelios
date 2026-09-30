const TELEPROMPTER_MAX_SCRIPT_BYTES: usize = 200_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct TeleprompterDocument {
    script: String,
    speed: f64,
    font_size: u32,
    line_height: f64,
    opacity: u32,
    alignment: String,
    mirrored: bool,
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

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct StoredTeleprompter {
    document: TeleprompterDocument,
    x: Option<i32>,
    y: Option<i32>,
    width: u32,
    height: u32,
}

impl Default for StoredTeleprompter {
    fn default() -> Self {
        Self {
            document: TeleprompterDocument::default(),
            x: None,
            y: None,
            width: 780,
            height: 320,
        }
    }
}

#[derive(Default)]
struct TeleprompterRuntime {
    stored: StoredTeleprompter,
    loaded: bool,
    visible: bool,
    playing: bool,
    revision: u64,
    reset_revision: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TeleprompterSnapshot {
    document: TeleprompterDocument,
    visible: bool,
    playing: bool,
    revision: u64,
    reset_revision: u64,
}

fn teleprompter_runtime() -> &'static Mutex<TeleprompterRuntime> {
    static STATE: OnceLock<Mutex<TeleprompterRuntime>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(TeleprompterRuntime::default()))
}

fn teleprompter_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("teleprompter.json"))
        .map_err(|error| format!("could not resolve the teleprompter data directory: {error}"))
}

fn ensure_teleprompter_loaded(app: &tauri::AppHandle, state: &mut TeleprompterRuntime) {
    if state.loaded {
        return;
    }
    state.loaded = true;
    let Ok(path) = teleprompter_path(app) else {
        return;
    };
    let bytes = std::fs::read(&path)
        .or_else(|_| std::fs::read(path.with_extension("json.bak")));
    let Ok(bytes) = bytes else {
        return;
    };
    if let Ok(stored) = serde_json::from_slice::<StoredTeleprompter>(&bytes) {
        state.stored = stored;
        normalize_teleprompter_document(&mut state.stored.document);
        state.stored.width = state.stored.width.clamp(420, 1600);
        state.stored.height = state.stored.height.clamp(180, 900);
    }
}

fn normalize_teleprompter_document(document: &mut TeleprompterDocument) {
    if document.script.len() > TELEPROMPTER_MAX_SCRIPT_BYTES {
        document
            .script
            .truncate(document.script.floor_char_boundary(TELEPROMPTER_MAX_SCRIPT_BYTES));
    }
    document.speed = document.speed.clamp(10.0, 240.0);
    document.font_size = document.font_size.clamp(20, 96);
    document.line_height = document.line_height.clamp(1.1, 2.2);
    document.opacity = document.opacity.clamp(35, 100);
    if !matches!(document.alignment.as_str(), "left" | "center" | "right") {
        document.alignment = String::from("left");
    }
}

fn write_teleprompter(app: &tauri::AppHandle, stored: &StoredTeleprompter) -> Result<(), String> {
    let path = teleprompter_path(app)?;
    let parent = path
        .parent()
        .ok_or_else(|| String::from("invalid teleprompter data path"))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create teleprompter data directory: {error}"))?;
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let bytes = serde_json::to_vec_pretty(stored)
        .map_err(|error| format!("could not encode teleprompter data: {error}"))?;
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not create teleprompter data: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write teleprompter data: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush teleprompter data: {error}"))?;
    drop(file);
    let backup = path.with_extension("json.bak");
    if backup.exists() {
        let _ = std::fs::remove_file(&backup);
    }
    if path.exists() {
        std::fs::rename(&path, &backup)
            .map_err(|error| format!("could not stage existing teleprompter data: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&temporary, &path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, &path);
        }
        return Err(format!("could not finish saving teleprompter data: {error}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_file(backup);
    }
    Ok(())
}

fn teleprompter_snapshot(state: &TeleprompterRuntime) -> TeleprompterSnapshot {
    TeleprompterSnapshot {
        document: state.stored.document.clone(),
        visible: state.visible,
        playing: state.playing,
        revision: state.revision,
        reset_revision: state.reset_revision,
    }
}

#[tauri::command]
fn get_teleprompter_state(
    after_revision: Option<u64>,
    app: tauri::AppHandle,
) -> Option<TeleprompterSnapshot> {
    let mut state = teleprompter_runtime().lock().unwrap();
    ensure_teleprompter_loaded(&app, &mut state);
    if after_revision == Some(state.revision) {
        None
    } else {
        Some(teleprompter_snapshot(&state))
    }
}

#[tauri::command]
fn save_teleprompter(
    mut document: TeleprompterDocument,
    app: tauri::AppHandle,
) -> OpResult<TeleprompterSnapshot> {
    normalize_teleprompter_document(&mut document);
    let mut state = teleprompter_runtime().lock().unwrap();
    ensure_teleprompter_loaded(&app, &mut state);
    state.stored.document = document;
    state.revision = state.revision.wrapping_add(1);
    if let Err(error) = write_teleprompter(&app, &state.stored) {
        return OpResult::err(error);
    }
    OpResult::ok(teleprompter_snapshot(&state))
}

#[tauri::command]
fn show_teleprompter(app: tauri::AppHandle) -> OpResult<()> {
    let Some(window) = app.get_webview_window("teleprompter") else {
        return OpResult::err("teleprompter window is unavailable");
    };
    let stored = {
        let mut state = teleprompter_runtime().lock().unwrap();
        ensure_teleprompter_loaded(&app, &mut state);
        if state.stored.document.script.trim().is_empty() {
            return OpResult::err("Add a script before showing the teleprompter.");
        }
        state.stored.clone()
    };
    position_teleprompter(&app, &window, &stored);
    configure_floating_window(&window);
    if !require_window_capture_excluded(&window) {
        return OpResult::err("Windows could not exclude the teleprompter from recording.");
    }
    if let Err(error) = window.show() {
        return OpResult::err(format!("could not show teleprompter: {error}"));
    }
    let mut state = teleprompter_runtime().lock().unwrap();
    state.visible = true;
    state.revision = state.revision.wrapping_add(1);
    OpResult::ok(())
}

#[tauri::command]
fn hide_teleprompter(app: tauri::AppHandle, app_state: State<AppState>) -> OpResult<()> {
    if let Some(window) = app.get_webview_window("teleprompter") {
        if let Err(error) = window.hide() {
            return OpResult::err(format!("could not hide teleprompter: {error}"));
        }
    }
    let mut state = teleprompter_runtime().lock().unwrap();
    state.visible = false;
    state.playing = false;
    state.revision = state.revision.wrapping_add(1);
    if let Some(recording) = app_state.0.lock().unwrap().as_ref() {
        recording.set_cursor_suppressed(false);
    }
    OpResult::ok(())
}

#[tauri::command]
fn set_teleprompter_playing(playing: bool) -> OpResult<()> {
    let mut state = teleprompter_runtime().lock().unwrap();
    if !state.visible {
        return OpResult::err("teleprompter is not visible");
    }
    state.playing = playing;
    state.revision = state.revision.wrapping_add(1);
    OpResult::ok(())
}

#[tauri::command]
fn restart_teleprompter() -> OpResult<()> {
    let mut state = teleprompter_runtime().lock().unwrap();
    state.playing = false;
    state.reset_revision = state.reset_revision.wrapping_add(1);
    state.revision = state.revision.wrapping_add(1);
    OpResult::ok(())
}

#[tauri::command]
fn start_teleprompter_drag(app: tauri::AppHandle) -> OpResult<()> {
    let Some(window) = app.get_webview_window("teleprompter") else {
        return OpResult::err("teleprompter window is unavailable");
    };
    match window.start_dragging() {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(format!("could not move teleprompter: {error}")),
    }
}

fn position_teleprompter(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    stored: &StoredTeleprompter,
) {
    let monitor = app
        .get_webview_window("main")
        .and_then(|main| main.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let work = monitor.work_area();
    let width = stored.width.min(work.size.width).max(420);
    let height = stored.height.min(work.size.height).max(180);
    let min_x = work.position.x;
    let max_x = min_x + work.size.width.saturating_sub(width) as i32;
    let min_y = work.position.y;
    let max_y = min_y + work.size.height.saturating_sub(height) as i32;
    let x = stored
        .x
        .unwrap_or(min_x + (work.size.width.saturating_sub(width) / 2) as i32)
        .clamp(min_x, max_x);
    let y = stored.y.unwrap_or(min_y + 32).clamp(min_y, max_y);
    let _ = window.set_size(tauri::PhysicalSize::new(width, height));
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
}

fn persist_teleprompter_bounds(window: &tauri::Window) {
    static SAVE_REVISION: AtomicU64 = AtomicU64::new(0);

    let (Ok(position), Ok(size)) = (window.outer_position(), window.outer_size()) else {
        return;
    };
    let app = window.app_handle().clone();
    {
        let mut state = teleprompter_runtime().lock().unwrap();
        ensure_teleprompter_loaded(&app, &mut state);
        state.stored.x = Some(position.x);
        state.stored.y = Some(position.y);
        state.stored.width = size.width.clamp(420, 1600);
        state.stored.height = size.height.clamp(180, 900);
    }
    let revision = SAVE_REVISION.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if SAVE_REVISION.load(Ordering::Relaxed) != revision {
            return;
        }
        let stored = teleprompter_runtime().lock().unwrap().stored.clone();
        if let Err(error) = write_teleprompter(&app, &stored) {
            eprintln!("could not save teleprompter bounds: {error}");
        }
    });
}

#[cfg(test)]
mod teleprompter_tests {
    use super::*;

    #[test]
    fn document_values_are_bounded() {
        let mut document = TeleprompterDocument {
            speed: 500.0,
            font_size: 5,
            line_height: 5.0,
            opacity: 2,
            alignment: String::from("right"),
            ..TeleprompterDocument::default()
        };
        normalize_teleprompter_document(&mut document);
        assert_eq!(document.speed, 240.0);
        assert_eq!(document.font_size, 20);
        assert_eq!(document.line_height, 2.2);
        assert_eq!(document.opacity, 35);
        assert_eq!(document.alignment, "right");

        document.alignment = String::from("unsupported");
        normalize_teleprompter_document(&mut document);
        assert_eq!(document.alignment, "left");
    }
}
