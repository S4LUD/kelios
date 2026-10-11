const NOTES_MAX_TEXT_BYTES: usize = 20_000;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct NotesDocument {
    text: String,
    font_size: u32,
    opacity: u32,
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

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct StoredNotes {
    document: NotesDocument,
    x: Option<i32>,
    y: Option<i32>,
    width: u32,
    height: u32,
}

impl Default for StoredNotes {
    fn default() -> Self {
        Self {
            document: NotesDocument::default(),
            x: None,
            y: None,
            width: 340,
            height: 260,
        }
    }
}

#[derive(Default)]
struct NotesRuntime {
    stored: StoredNotes,
    loaded: bool,
    visible: bool,
    revision: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NotesSnapshot {
    document: NotesDocument,
    visible: bool,
    revision: u64,
}

fn notes_runtime() -> &'static Mutex<NotesRuntime> {
    static STATE: OnceLock<Mutex<NotesRuntime>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(NotesRuntime::default()))
}

fn notes_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|directory| directory.join("invisible-notes.json"))
        .map_err(|error| format!("could not locate saved notes: {error}"))
}

fn normalize_notes(document: &mut NotesDocument) {
    if document.text.len() > NOTES_MAX_TEXT_BYTES {
        document
            .text
            .truncate(document.text.floor_char_boundary(NOTES_MAX_TEXT_BYTES));
    }
    document.font_size = document.font_size.clamp(14, 40);
    document.opacity = document.opacity.clamp(35, 100);
}

fn ensure_notes_loaded(app: &tauri::AppHandle, state: &mut NotesRuntime) {
    if state.loaded {
        return;
    }
    state.loaded = true;
    let Ok(path) = notes_path(app) else {
        return;
    };
    for source in [path.clone(), path.with_extension("json.bak")] {
        if source
            .metadata()
            .is_ok_and(|metadata| metadata.len() > 128_000)
        {
            continue;
        }
        let Ok(bytes) = std::fs::read(source) else {
            continue;
        };
        let Ok(mut stored) = serde_json::from_slice::<StoredNotes>(&bytes) else {
            continue;
        };
        normalize_notes(&mut stored.document);
        stored.width = stored.width.clamp(220, 1000);
        stored.height = stored.height.clamp(140, 900);
        state.stored = stored;
        break;
    }
}

fn write_notes(app: &tauri::AppHandle, stored: &StoredNotes) -> Result<(), String> {
    let path = notes_path(app)?;
    let parent = path
        .parent()
        .ok_or_else(|| String::from("invalid notes path"))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create notes folder: {error}"))?;
    let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let backup = path.with_extension("json.bak");
    let bytes = serde_json::to_vec_pretty(stored)
        .map_err(|error| format!("could not encode notes: {error}"))?;
    let mut file = std::fs::File::create(&temporary)
        .map_err(|error| format!("could not save notes: {error}"))?;
    std::io::Write::write_all(&mut file, &bytes)
        .map_err(|error| format!("could not write notes: {error}"))?;
    file.sync_all()
        .map_err(|error| format!("could not flush notes: {error}"))?;
    drop(file);
    if backup.exists() {
        std::fs::remove_file(&backup)
            .map_err(|error| format!("could not update notes backup: {error}"))?;
    }
    if path.exists() {
        std::fs::rename(&path, &backup)
            .map_err(|error| format!("could not back up notes: {error}"))?;
    }
    if let Err(error) = std::fs::rename(&temporary, &path) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, &path);
        }
        return Err(format!("could not finish saving notes: {error}"));
    }
    Ok(())
}

fn notes_snapshot(state: &NotesRuntime) -> NotesSnapshot {
    NotesSnapshot {
        document: state.stored.document.clone(),
        visible: state.visible,
        revision: state.revision,
    }
}

#[tauri::command]
fn get_notes_state(after_revision: Option<u64>, app: tauri::AppHandle) -> Option<NotesSnapshot> {
    let mut state = notes_runtime().lock().unwrap();
    ensure_notes_loaded(&app, &mut state);
    (after_revision != Some(state.revision)).then(|| notes_snapshot(&state))
}

#[tauri::command]
fn save_notes(mut document: NotesDocument, app: tauri::AppHandle) -> OpResult<NotesSnapshot> {
    if document.text.len() > NOTES_MAX_TEXT_BYTES {
        return OpResult::err("This note is too long. Shorten it before saving (20 KB maximum).");
    }
    normalize_notes(&mut document);
    let mut state = notes_runtime().lock().unwrap();
    ensure_notes_loaded(&app, &mut state);
    let mut stored = state.stored.clone();
    stored.document = document;
    if let Err(error) = write_notes(&app, &stored) {
        return OpResult::err(error);
    }
    state.stored = stored;
    state.revision = state.revision.wrapping_add(1);
    OpResult::ok(notes_snapshot(&state))
}

#[tauri::command]
fn show_notes(app: tauri::AppHandle) -> OpResult<()> {
    let Some(window) = app.get_webview_window("invisible-notes") else {
        return OpResult::err("notes window is unavailable");
    };
    let stored = {
        let mut state = notes_runtime().lock().unwrap();
        ensure_notes_loaded(&app, &mut state);
        if state.stored.document.text.trim().is_empty() {
            return OpResult::err("Write a note before showing it.");
        }
        state.stored.clone()
    };
    configure_floating_window(&window);
    if !require_window_capture_excluded(&window) {
        let _ = window.hide();
        let mut state = notes_runtime().lock().unwrap();
        state.visible = false;
        state.revision = state.revision.wrapping_add(1);
        return OpResult::err("Notes could not be hidden from recording on this device.");
    }
    position_notes(&app, &window, &stored);
    if let Err(error) = window.show() {
        return OpResult::err(format!("could not show notes: {error}"));
    }
    let mut state = notes_runtime().lock().unwrap();
    state.visible = true;
    state.revision = state.revision.wrapping_add(1);
    OpResult::ok(())
}

#[tauri::command]
fn hide_notes(app: tauri::AppHandle, app_state: State<AppState>) -> OpResult<()> {
    if let Some(window) = app.get_webview_window("invisible-notes") {
        if let Err(error) = window.hide() {
            return OpResult::err(format!("could not hide notes: {error}"));
        }
    }
    let mut state = notes_runtime().lock().unwrap();
    state.visible = false;
    state.revision = state.revision.wrapping_add(1);
    if let Some(recording) = app_state.0.lock().unwrap().as_ref() {
        set_other_recording_cursor_suppressed(recording, false);
    }
    OpResult::ok(())
}

fn position_notes(app: &tauri::AppHandle, window: &tauri::WebviewWindow, stored: &StoredNotes) {
    let saved_monitor = stored.x.zip(stored.y).and_then(|(x, y)| {
        app.available_monitors().ok()?.into_iter().find(|monitor| {
            let work = monitor.work_area();
            x >= work.position.x
                && y >= work.position.y
                && i64::from(x) < i64::from(work.position.x) + i64::from(work.size.width)
                && i64::from(y) < i64::from(work.position.y) + i64::from(work.size.height)
        })
    });
    let monitor = saved_monitor
        .or_else(|| {
            app.get_webview_window("main")
                .and_then(|main| main.current_monitor().ok().flatten())
        })
        .or_else(|| app.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        return;
    };
    let work = monitor.work_area();
    let scale = monitor.scale_factor();
    let width = ((f64::from(stored.width) * scale).round() as u32)
        .min(work.size.width)
        .max(1);
    let height = ((f64::from(stored.height) * scale).round() as u32)
        .min(work.size.height)
        .max(1);
    let max_x = work.position.x + work.size.width.saturating_sub(width) as i32;
    let max_y = work.position.y + work.size.height.saturating_sub(height) as i32;
    let x = stored
        .x
        .unwrap_or(max_x - (24.0 * scale) as i32)
        .clamp(work.position.x, max_x);
    let y = stored
        .y
        .unwrap_or(work.position.y + (80.0 * scale) as i32)
        .clamp(work.position.y, max_y);
    let _ = window.set_size(tauri::PhysicalSize::new(width, height));
    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
}

fn persist_notes_bounds(window: &tauri::Window) {
    static SAVE_REVISION: AtomicU64 = AtomicU64::new(0);
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.outer_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let app = window.app_handle().clone();
    {
        let mut state = notes_runtime().lock().unwrap();
        ensure_notes_loaded(&app, &mut state);
        // Creation-time resize events must not replace the saved overlay bounds.
        if !state.visible {
            return;
        }
        state.stored.x = Some(position.x);
        state.stored.y = Some(position.y);
        state.stored.width = (f64::from(size.width) / scale).round().clamp(220.0, 1000.0) as u32;
        state.stored.height = (f64::from(size.height) / scale).round().clamp(140.0, 900.0) as u32;
    }
    let revision = SAVE_REVISION
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1);
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if SAVE_REVISION.load(Ordering::Relaxed) != revision {
            return;
        }
        let state = notes_runtime().lock().unwrap();
        if let Err(error) = write_notes(&app, &state.stored) {
            eprintln!("could not save notes position: {error}");
        }
    });
}

#[cfg(test)]
mod notes_tests {
    use super::*;

    #[test]
    fn notes_limit_text_without_breaking_unicode_and_bound_readability() {
        let mut document = NotesDocument {
            text: "🎬".repeat(6000),
            font_size: 1,
            opacity: 200,
        };
        normalize_notes(&mut document);
        assert_eq!(document.text.len(), NOTES_MAX_TEXT_BYTES);
        assert_eq!(document.font_size, 14);
        assert_eq!(document.opacity, 100);
    }

    #[test]
    fn saved_notes_do_not_automatically_become_visible() {
        let stored: StoredNotes =
            serde_json::from_str(r#"{"document":{"text":"My talking points"}}"#).unwrap();
        let runtime = NotesRuntime {
            stored,
            ..NotesRuntime::default()
        };
        assert!(!notes_snapshot(&runtime).visible);
        assert_eq!(runtime.stored.document.text, "My talking points");
    }
}
