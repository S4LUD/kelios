fn require_main_window(window: &tauri::WebviewWindow) -> Result<(), OpResult<()>> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err(OpResult::err("window action is only available on the main window"))
    }
}

#[cfg(target_os = "windows")]
fn use_default_native_window_border(window: &tauri::WebviewWindow) {
    use std::mem::size_of;
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT,
        },
    };

    let Ok(tauri_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let color = DWMWA_COLOR_DEFAULT;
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
        eprintln!("could not restore the default main window border");
    }
}

#[cfg(not(target_os = "windows"))]
fn use_default_native_window_border(_window: &tauri::WebviewWindow) {}

#[cfg(target_os = "windows")]
fn remove_native_window_border(window: &tauri::WebviewWindow) {
    use std::mem::size_of;
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE},
    };

    let Ok(tauri_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let color = DWMWA_COLOR_NONE;
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&color as *const u32).cast(),
            size_of::<u32>() as u32,
        )
    };
}

#[cfg(not(target_os = "windows"))]
fn remove_native_window_border(_window: &tauri::WebviewWindow) {}

fn sync_main_window_frame(window: &tauri::WebviewWindow) {
    if window.label() != "main" {
        return;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    set_main_window_frame(window, maximized);
}

fn set_main_window_frame(window: &tauri::WebviewWindow, maximized: bool) {
    sync_native_window_frame(window, maximized);
    let value = if maximized { "true" } else { "false" };
    let _ = window.eval(format!(
        "document.documentElement.setAttribute('data-window-maximized', '{value}')"
    ));
}

#[cfg(target_os = "windows")]
fn sync_native_window_frame(window: &tauri::WebviewWindow, maximized: bool) {
    use windows::Win32::{
        Foundation::HWND,
        Graphics::Dwm::{
            DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
            DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
        },
    };

    let Ok(tauri_hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(tauri_hwnd.0.cast());
    let corner = if maximized {
        DWMWCP_DONOTROUND
    } else {
        DWMWCP_ROUND
    };
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of_val(&corner) as u32,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn sync_native_window_frame(_window: &tauri::WebviewWindow, _maximized: bool) {}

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
    if !state.18.lock().unwrap().editor_active {
        return OpResult::err("maximizing is only available in the editor");
    }
    let was_maximized = match window.is_maximized() {
        Ok(maximized) => maximized,
        Err(error) => return OpResult::err(format!("could not read window state: {error}")),
    };
    let result: Result<(), String> = (|| {
        if was_maximized {
            // Recompute against the current monitor, not the monitor where
            // the editor happened to open before it was moved.
            let (size, position) = editor_restored_window_bounds(&window)?;
            window.set_min_size(Some(size)).map_err(|error| format!("could not set editor minimum size: {error}"))?;
            window.unmaximize().map_err(|error| format!("could not restore the editor: {error}"))?;
            transition_window_bounds(&window, size, position, false)?;
        } else {
            window.maximize().map_err(|error| format!("could not maximize the editor: {error}"))?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            set_main_window_frame(&window, !was_maximized);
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
    match hide_main_window(&window) {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(format!("could not hide Kelios: {error}")),
    }
}
