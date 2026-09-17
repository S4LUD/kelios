fn require_main_window(window: &tauri::WebviewWindow) -> Result<(), OpResult<()>> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(OpResult::err("window action is only available on the main window"))
    }
}

#[cfg(target_os = "windows")]
fn remove_native_window_border(window: &tauri::WebviewWindow) {
    use std::mem::size_of;
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE,
        },
    };

    let Ok(tauri_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let color = DWMWA_COLOR_NONE;
    if unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&color as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    }
    .is_err()
    {
        eprintln!("could not disable the main window border");
    }
}

#[cfg(not(target_os = "windows"))]
fn remove_native_window_border(_window: &tauri::WebviewWindow) {}

fn sync_main_window_frame(window: &tauri::WebviewWindow) {
    if window.label() != "main" {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    let value = if maximized { "true" } else { "false" };
    let _ = window.eval(format!(
        "document.documentElement.setAttribute('data-window-maximized', '{value}')"
    ));
}

#[tauri::command]
fn minimize_main_window(window: tauri::WebviewWindow) -> OpResult<()> {
    if let Err(error) = require_main_window(&window) {
        return error;
    }
    match window.minimize() {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(format!("could not minimize Kelios: {error}")),
    }
}

#[tauri::command]
fn toggle_main_window_maximized(
    window: tauri::WebviewWindow,
    state: State<AppState>,
) -> OpResult<()> {
    if let Err(error) = require_main_window(&window) {
        return error;
    }
    if !state.19.lock().unwrap().editor_active {
        return OpResult::err("maximizing is only available in the editor");
    }
    let result = match window.is_maximized() {
        Ok(true) => window.unmaximize(),
        Ok(false) => window.maximize(),
        Err(error) => return OpResult::err(format!("could not read window state: {error}")),
    };
    match result {
        Ok(()) => {
            sync_main_window_frame(&window);
            OpResult::ok(())
        }
        Err(error) => OpResult::err(format!("could not resize Kelios: {error}")),
    }
}

#[tauri::command]
fn close_main_window(window: tauri::WebviewWindow) -> OpResult<()> {
    if let Err(error) = require_main_window(&window) {
        return error;
    }
    match window.close() {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(format!("could not close Kelios: {error}")),
    }
}
