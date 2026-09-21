#[derive(Serialize)]
struct SourcePickerContext {
    request_id: u64,
    kind: String,
    selected_id: String,
}

#[derive(Serialize)]
struct SourcePickerPoll {
    completed: bool,
    selected_id: Option<String>,
}

// Includes a transparent 24px gutter around the 740x500 visible surface so
// its CSS elevation is never clipped by the native window boundary.
const SOURCE_PICKER_WIDTH: f64 = 788.0;
const SOURCE_PICKER_HEIGHT: f64 = 548.0;

#[tauri::command]
async fn open_source_picker_window(
    kind: String,
    selected_id: String,
    app: tauri::AppHandle,
) -> OpResult<()> {
    if kind != "display" && kind != "window" {
        return OpResult::err("unsupported capture source type");
    }
    if app.get_webview_window("source-picker").is_some() {
        return OpResult::err("source picker is already open");
    }
    let Some(main) = app.get_webview_window("main") else {
        return OpResult::err("main window is unavailable");
    };
    let state: State<AppState> = app.state();
    {
        let mut picker_state = state.17.lock().unwrap();
        picker_state.request_id = picker_state.request_id.wrapping_add(1).max(1);
        picker_state.kind = kind;
        picker_state.selected_id = selected_id;
        picker_state.outcome = None;
    }
    let mut builder = tauri::WebviewWindowBuilder::new(
        &app,
        "source-picker",
        tauri::WebviewUrl::App("/#source-picker".into()),
    )
    .title("Choose what to record")
    .inner_size(SOURCE_PICKER_WIDTH, SOURCE_PICKER_HEIGHT)
    .decorations(false)
    .transparent(true)
    .resizable(false)
    .minimizable(false)
    .maximizable(false)
    .closable(false)
    .skip_taskbar(true)
    .shadow(false)
    .focused(false)
    .visible(false);
    if let Some(position) = initial_picker_position(&main) {
        builder = builder.position(position.x, position.y);
    }
    let builder = match builder.parent(&main) {
        Ok(builder) => builder,
        Err(error) => return OpResult::err(format!("could not own source picker: {error}")),
    };
    let picker = match builder.build() {
        Ok(picker) => picker,
        Err(error) => return OpResult::err(format!("could not create source picker: {error}")),
    };
    remove_native_window_border(&picker);
    set_window_capture_excluded(&picker, true);
    center_picker_over_parent(&main, &picker);
    OpResult::ok(())
}

fn initial_picker_position(parent: &tauri::WebviewWindow) -> Option<tauri::LogicalPosition<f64>> {
    let scale = parent.scale_factor().ok()?;
    let parent_position = parent.outer_position().ok()?;
    let parent_size = parent.outer_size().ok()?;
    let picker_width = (SOURCE_PICKER_WIDTH * scale).round() as i32;
    let picker_height = (SOURCE_PICKER_HEIGHT * scale).round() as i32;
    let mut x = parent_position.x + (parent_size.width as i32 - picker_width) / 2;
    let mut y = parent_position.y + (parent_size.height as i32 - picker_height) / 2;
    if let Ok(Some(monitor)) = parent.current_monitor() {
        let origin = monitor.position();
        let bounds = monitor.size();
        let right = origin.x + (bounds.width as i32 - picker_width).max(0);
        let bottom = origin.y + (bounds.height as i32 - picker_height).max(0);
        x = x.clamp(origin.x, right);
        y = y.clamp(origin.y, bottom);
    }
    Some(tauri::PhysicalPosition::new(x, y).to_logical(scale))
}

#[tauri::command]
fn show_source_picker_window(
    request_id: u64,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    if state.17.lock().unwrap().request_id != request_id {
        return OpResult::err("source picker request expired");
    }
    let Some(picker) = app.get_webview_window("source-picker") else {
        return OpResult::err("source picker window is unavailable");
    };
    if let Some(main) = app.get_webview_window("main") {
        center_picker_over_parent(&main, &picker);
        let _ = main.set_enabled(false);
    }
    set_window_capture_excluded(&picker, true);
    if let Err(error) = picker.show().and_then(|()| picker.set_focus()) {
        let _ = picker.hide();
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_enabled(true);
        }
        return OpResult::err(format!("could not open source picker: {error}"));
    }
    OpResult::ok(())
}

fn center_picker_over_parent(parent: &tauri::WebviewWindow, picker: &tauri::WebviewWindow) {
    let (Ok(parent_position), Ok(parent_size), Ok(picker_size)) = (
        parent.outer_position(),
        parent.outer_size(),
        picker.outer_size(),
    ) else {
        let _ = picker.center();
        return;
    };
    let mut x = parent_position.x + (parent_size.width as i32 - picker_size.width as i32) / 2;
    let mut y = parent_position.y + (parent_size.height as i32 - picker_size.height as i32) / 2;
    if let Ok(Some(monitor)) = parent.current_monitor() {
        let origin = monitor.position();
        let bounds = monitor.size();
        let right = origin.x + (bounds.width as i32 - picker_size.width as i32).max(0);
        let bottom = origin.y + (bounds.height as i32 - picker_size.height as i32).max(0);
        x = x.clamp(origin.x, right);
        y = y.clamp(origin.y, bottom);
    }
    let _ = picker.set_position(tauri::PhysicalPosition::new(x, y));
}

#[tauri::command]
fn get_source_picker_context(state: State<AppState>) -> SourcePickerContext {
    let picker = state.17.lock().unwrap();
    SourcePickerContext {
        request_id: picker.request_id,
        kind: picker.kind.clone(),
        selected_id: picker.selected_id.clone(),
    }
}

#[tauri::command]
fn complete_source_picker(
    kind: String,
    selected_id: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    if let Some(id) = selected_id.as_ref() {
        if kind != "display" && kind != "window" {
            return OpResult::err("unsupported capture source type");
        }
        let valid = kelios_engine::list_capture_sources().iter().any(|source| {
            source.id == *id
                && matches!(
                    (&source.kind, kind.as_str()),
                    (kelios_engine::CaptureSourceKind::Display, "display")
                        | (kelios_engine::CaptureSourceKind::Window, "window")
                )
        });
        if !valid {
            return OpResult::err("the selected capture source is no longer available");
        }
    }
    state.17.lock().unwrap().outcome = Some(selected_id);
    close_source_picker_windows(&app);
    OpResult::ok(())
}

fn close_source_picker_windows(app: &tauri::AppHandle) {
    if let Some(picker) = app.get_webview_window("source-picker") {
        let _ = picker.destroy();
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_enabled(true);
        let _ = main.set_focus();
    }
}

#[tauri::command]
fn take_source_picker_result(state: State<AppState>) -> SourcePickerPoll {
    let mut picker = state.17.lock().unwrap();
    match picker.outcome.take() {
        Some(selected_id) => SourcePickerPoll {
            completed: true,
            selected_id,
        },
        None => SourcePickerPoll {
            completed: false,
            selected_id: None,
        },
    }
}
