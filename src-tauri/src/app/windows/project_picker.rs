#[derive(Serialize)]
struct ProjectPickerPoll {
    completed: bool,
    selected_path: Option<String>,
}

const PROJECT_PICKER_WIDTH: f64 = 960.0;
const PROJECT_PICKER_HEIGHT: f64 = 640.0;

#[tauri::command]
async fn open_project_picker_window(app: tauri::AppHandle) -> OpResult<()> {
    if app.get_webview_window("project-picker").is_some() {
        return OpResult::err("project library is already open");
    }
    let Some(main) = app.get_webview_window("main") else {
        return OpResult::err("main window is unavailable");
    };
    let (picker_width, picker_height) = project_picker_size(&main);
    let state: State<AppState> = app.state();
    {
        let mut picker = state.17.lock().unwrap();
        picker.request_id = picker.request_id.wrapping_add(1).max(1);
        picker.outcome = None;
    }
    let mut builder = tauri::WebviewWindowBuilder::new(
        &app,
        "project-picker",
        tauri::WebviewUrl::App("/#projects".into()),
    )
    .title("Kelios projects")
    .devtools(false)
    .inner_size(picker_width, picker_height)
    .min_inner_size(720.0_f64.min(picker_width), 480.0_f64.min(picker_height))
    .decorations(false)
    .transparent(true)
    .resizable(true)
    .minimizable(false)
    .maximizable(true)
    .closable(false)
    .skip_taskbar(true)
    .shadow(false)
    .focused(false)
    .visible(false);
    if let Some(position) = project_picker_position(&main, picker_width, picker_height) {
        builder = builder.position(position.x, position.y);
    }
    let builder = match builder.parent(&main) {
        Ok(builder) => builder,
        Err(error) => return OpResult::err(format!("could not own project library: {error}")),
    };
    let picker = match builder.build() {
        Ok(picker) => picker,
        Err(error) => return OpResult::err(format!("could not create project library: {error}")),
    };
    remove_native_window_border(&picker);
    set_window_capture_excluded(&picker, false);
    center_project_picker(&main, &picker);
    OpResult::ok(())
}

fn project_picker_size(parent: &tauri::WebviewWindow) -> (f64, f64) {
    let Ok(scale) = parent.scale_factor() else {
        return (PROJECT_PICKER_WIDTH, PROJECT_PICKER_HEIGHT);
    };
    let Ok(Some(monitor)) = parent.current_monitor() else {
        return (PROJECT_PICKER_WIDTH, PROJECT_PICKER_HEIGHT);
    };
    let available_width = monitor.size().width as f64 / scale - 32.0;
    let available_height = monitor.size().height as f64 / scale - 32.0;
    (
        PROJECT_PICKER_WIDTH.min(available_width.max(480.0)),
        PROJECT_PICKER_HEIGHT.min(available_height.max(400.0)),
    )
}

fn project_picker_position(
    parent: &tauri::WebviewWindow,
    width: f64,
    height: f64,
) -> Option<tauri::LogicalPosition<f64>> {
    let scale = parent.scale_factor().ok()?;
    let parent_position = parent.outer_position().ok()?;
    let parent_size = parent.outer_size().ok()?;
    let width_px = (width * scale).round() as i32;
    let height_px = (height * scale).round() as i32;
    let mut x = parent_position.x + (parent_size.width as i32 - width_px) / 2;
    let mut y = parent_position.y + (parent_size.height as i32 - height_px) / 2;
    if let Ok(Some(monitor)) = parent.current_monitor() {
        let origin = monitor.position();
        let bounds = monitor.size();
        x = x.clamp(origin.x, origin.x + (bounds.width as i32 - width_px).max(0));
        y = y.clamp(origin.y, origin.y + (bounds.height as i32 - height_px).max(0));
    }
    Some(tauri::PhysicalPosition::new(x, y).to_logical(scale))
}

fn center_project_picker(parent: &tauri::WebviewWindow, picker: &tauri::WebviewWindow) {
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
        x = x.clamp(
            origin.x,
            origin.x + (bounds.width as i32 - picker_size.width as i32).max(0),
        );
        y = y.clamp(
            origin.y,
            origin.y + (bounds.height as i32 - picker_size.height as i32).max(0),
        );
    }
    let _ = picker.set_position(tauri::PhysicalPosition::new(x, y));
}

#[tauri::command]
fn get_project_picker_request_id(state: State<AppState>) -> u64 {
    state.17.lock().unwrap().request_id
}

#[tauri::command]
fn show_project_picker_window(
    request_id: u64,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    if state.17.lock().unwrap().request_id != request_id {
        return OpResult::err("project library request expired");
    }
    let Some(picker) = app.get_webview_window("project-picker") else {
        return OpResult::err("project library window is unavailable");
    };
    if let Some(main) = app.get_webview_window("main") {
        center_project_picker(&main, &picker);
        let _ = main.set_enabled(false);
    }
    set_window_capture_excluded(&picker, false);
    if let Err(error) = picker.show().and_then(|()| picker.set_focus()) {
        close_project_picker_window(&app);
        return OpResult::err(format!("could not show project library: {error}"));
    }
    OpResult::ok(())
}

#[tauri::command]
fn complete_project_picker(
    selected_path: Option<String>,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    state.17.lock().unwrap().outcome = Some(selected_path);
    close_project_picker_window(&app);
    OpResult::ok(())
}

fn close_project_picker_window(app: &tauri::AppHandle) {
    if let Some(picker) = app.get_webview_window("project-picker") {
        let _ = picker.destroy();
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_enabled(true);
        let _ = main.set_focus();
    }
}

#[tauri::command]
fn take_project_picker_result(state: State<AppState>) -> ProjectPickerPoll {
    let mut picker = state.17.lock().unwrap();
    match picker.outcome.take() {
        Some(selected_path) => ProjectPickerPoll {
            completed: true,
            selected_path,
        },
        None => ProjectPickerPoll {
            completed: false,
            selected_path: None,
        },
    }
}
