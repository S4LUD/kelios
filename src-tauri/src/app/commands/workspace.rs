#[tauri::command]
async fn set_main_workspace(
    editor: bool,
    reduced_motion: Option<bool>,
    app: tauri::AppHandle,
) -> Result<OpResult<()>, String> {
    let animate = !reduced_motion.unwrap_or(false);
    let result = tauri::async_runtime::spawn_blocking(move || {
        configure_main_workspace(&app, editor, animate)
    })
    .await
    .map_err(|error| format!("workspace transition did not complete: {error}"))?;
    Ok(match result {
        Ok(()) => OpResult::ok(()),
        Err(error) => OpResult::err(error),
    })
}

const COMPACT_WORKSPACE_WIDTH: f64 = 500.0;
const COMPACT_WORKSPACE_HEIGHT: f64 = 640.0;
fn compact_workspace_size(scale: f64) -> tauri::PhysicalSize<u32> {
    let scale=if scale.is_finite()&&scale>0.0{scale}else{1.0};
    tauri::LogicalSize::new(COMPACT_WORKSPACE_WIDTH,COMPACT_WORKSPACE_HEIGHT).to_physical(scale)
}

fn configure_main_workspace(
    app: &tauri::AppHandle,
    editor: bool,
    animate: bool,
) -> Result<(), String> {
    // Startup/hot reload reconciliation and navigation must not interleave.
    static TRANSITION: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    let _transition=TRANSITION.get_or_init(||Mutex::new(())).lock().unwrap();
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| String::from("main window is unavailable"))?;
    let maximized = window
        .is_maximized()
        .map_err(|error| format!("could not read window state: {error}"))?;
    let state: State<AppState> = app.state();
    if !editor { invalidate_editor_proposals(&state); }
    let (was_editor, compact_position) = {
        let workspace = state.18.lock().unwrap();
        (
            workspace.editor_active,
            workspace.recorder_position,
        )
    };
    if editor && was_editor {
        // The editor already owns the native bounds; do not learn compact
        // dimensions from this rectangle.
        if !maximized {
            window
                .maximize()
                .map_err(|error| format!("could not maximize the editor: {error}"))?;
        }
        return Ok(());
    }
    let saved_position = if editor {
        Some(
            window
                .outer_position()
                .map_err(|error| format!("could not save the compact window position: {error}"))?,
        )
    } else {
        compact_position
    };
    if editor {
        window.set_max_size(None::<tauri::LogicalSize<f64>>)
            .map_err(|error|format!("could not release compact size limit: {error}"))?;
        window.set_min_size(None::<tauri::LogicalSize<f64>>)
            .map_err(|error|format!("could not release compact minimum size: {error}"))?;
        window
            .set_maximizable(true)
            .map_err(|error| format!("could not enable maximizing: {error}"))?;
        window
            .set_resizable(true)
            .map_err(|error| format!("could not enable resizing: {error}"))?;
        // Seed the normal/restore rectangle before maximizing. Otherwise the
        // OS restores the compact recorder rectangle on the first unmaximize.
        let (editor_size, editor_position) = editor_restored_window_bounds(&window)?;
        window
            .set_min_size(Some(editor_size))
            .map_err(|error| format!("could not set the editor minimum size: {error}"))?;
        transition_window_bounds(&window, editor_size, editor_position, false)?;
        window
            .maximize()
            .map_err(|error| format!("could not maximize the editor: {error}"))?;
    } else {
        if maximized {
            window
                .unmaximize()
                .map_err(|error| format!("could not restore the compact window: {error}"))?;
        }
        window
            .set_min_size(None::<tauri::LogicalSize<f64>>)
            .map_err(|error| format!("could not clear the editor minimum size: {error}"))?;
        let size=compact_workspace_size(window.scale_factor().map_err(|error|format!("could not read workspace scale: {error}"))?);
        // Never learn recorder dimensions from the current window: it may
        // still contain editor bounds after a frontend hot reload.
        if was_editor || window.inner_size().map_err(|e|e.to_string())?!=size {
            let position=if was_editor{saved_position.unwrap_or_else(||centered_window_position(&window,size))}
                else{window.outer_position().unwrap_or_else(|_|centered_window_position(&window,size))};
            transition_window_bounds(&window, size, position, animate)?;
        }
        let fixed=tauri::LogicalSize::new(COMPACT_WORKSPACE_WIDTH,COMPACT_WORKSPACE_HEIGHT);
        window.set_min_size(Some(fixed)).map_err(|e|format!("could not lock compact minimum size: {e}"))?;
        window.set_max_size(Some(fixed)).map_err(|e|format!("could not lock compact maximum size: {e}"))?;
        window
            .set_resizable(false)
            .map_err(|error| format!("could not restore compact sizing: {error}"))?;
        window
            .set_maximizable(false)
            .map_err(|error| format!("could not disable compact maximizing: {error}"))?;
    }
    set_main_window_frame(&window, editor);
    let mut workspace = state.18.lock().unwrap();
    workspace.editor_active = editor;
    if !editor {state.24.lock().unwrap().invalidate();}
    workspace.recorder_position = if editor { saved_position } else { None };
    Ok(())
}
fn centered_window_position(
    window: &tauri::WebviewWindow,
    size: tauri::PhysicalSize<u32>,
) -> tauri::PhysicalPosition<i32> {
    let Ok(Some(monitor)) = window.current_monitor() else {
        return window.outer_position().unwrap_or_default();
    };
    let origin = monitor.position();
    let area = monitor.size();
    tauri::PhysicalPosition::new(
        origin.x + (area.width.saturating_sub(size.width) / 2) as i32,
        origin.y + (area.height.saturating_sub(size.height) / 2) as i32,
    )
}

fn editor_restored_window_bounds(
    window: &tauri::WebviewWindow,
) -> Result<(tauri::PhysicalSize<u32>, tauri::PhysicalPosition<i32>), String> {
    let monitor = window
        .current_monitor()
        .map_err(|error| format!("could not read the editor display: {error}"))?
        .or_else(|| window.primary_monitor().ok().flatten())
        .ok_or_else(|| String::from("no display is available for the editor"))?;
    let area = monitor.work_area();
    if area.size.width == 0 || area.size.height == 0 {
        return Err(String::from("the editor display has an invalid work area"));
    }
    Ok(editor_bounds_for_work_area(area.position, area.size))
}

fn editor_bounds_for_work_area(
    origin: tauri::PhysicalPosition<i32>,
    area: tauri::PhysicalSize<u32>,
) -> (tauri::PhysicalSize<u32>, tauri::PhysicalPosition<i32>) {
    // Physical coordinates avoid double-applying DPI scaling on mixed-DPI
    // monitors. Use the work area so taskbars/docks are never covered.
    let size = tauri::PhysicalSize::new(
        ((u64::from(area.width) * 3 / 4) as u32).max(1),
        ((u64::from(area.height) * 3 / 4) as u32).max(1),
    );
    let centered = |start: i32, available: u32, extent: u32| {
        (i64::from(start) + i64::from(available.saturating_sub(extent) / 2))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    let position = tauri::PhysicalPosition::new(
        centered(origin.x, area.width, size.width),
        centered(origin.y, area.height, size.height),
    );
    (size, position)
}

#[cfg(test)]
mod editor_window_sizing_tests {
    use super::*;
    #[test]
    fn compact_dimensions_are_fixed_logical_pixels_at_every_dpi() {
        for (scale,width,height) in [(1.0,500,640),(1.25,625,800),(1.5,750,960),(2.0,1000,1280)] {
            assert_eq!(compact_workspace_size(scale),tauri::PhysicalSize::new(width,height));
        }
        assert_eq!(compact_workspace_size(f64::NAN),tauri::PhysicalSize::new(500,640));
    }

    #[test]
    fn restored_editor_uses_75_percent_and_centers_inside_work_area() {
        let (size, position) = editor_bounds_for_work_area(
            tauri::PhysicalPosition::new(0, 0),
            tauri::PhysicalSize::new(1920, 1040),
        );
        assert_eq!(size, tauri::PhysicalSize::new(1440, 780));
        assert_eq!(position, tauri::PhysicalPosition::new(240, 130));
    }

    #[test]
    fn restored_editor_handles_negative_monitor_origins_and_high_dpi_pixels() {
        let (size, position) = editor_bounds_for_work_area(
            tauri::PhysicalPosition::new(-2880, 40),
            tauri::PhysicalSize::new(2880, 1560),
        );
        assert_eq!(size, tauri::PhysicalSize::new(2160, 1170));
        assert_eq!(position, tauri::PhysicalPosition::new(-2520, 235));
    }

    #[test]
    fn small_display_sizes_stay_inside_the_display() {
        let (size, position) = editor_bounds_for_work_area(
            tauri::PhysicalPosition::new(0, 0),
            tauri::PhysicalSize::new(1024, 600),
        );
        assert_eq!(size, tauri::PhysicalSize::new(768, 450));
        assert_eq!(position, tauri::PhysicalPosition::new(128, 75));
    }
}

/// Native windows do not inherit CSS transitions. Interpolate both dimensions
/// and position so workspace changes remain centered without a one-frame jump.
fn transition_window_bounds(
    window: &tauri::WebviewWindow,
    target_size: tauri::PhysicalSize<u32>,
    target_position: tauri::PhysicalPosition<i32>,
    animate: bool,
) -> Result<(), String> {
    const STEPS: u32 = 14;
    const FRAME_TIME: std::time::Duration = std::time::Duration::from_millis(13);

    let start_size = window
        .inner_size()
        .map_err(|error| format!("could not read the current window size: {error}"))?;
    let start_position = window
        .outer_position()
        .map_err(|error| format!("could not read the current window position: {error}"))?;

    // WebView2 repaints after each native resize. Repeatedly growing a
    // transparent, borderless window exposes the desktop at its right and
    // bottom edges until the next web frame. Keep the content fade, but make
    // the native Windows bounds change a single operation from this layer.
    let animate = animate && !cfg!(target_os = "windows");

    if !animate {
        window
            .set_position(target_position)
            .map_err(|error| format!("could not position the workspace: {error}"))?;
        return window
            .set_size(target_size)
            .map_err(|error| format!("could not size the workspace: {error}"));
    }

    for step in 1..=STEPS {
        let progress = step as f64 / STEPS as f64;
        let eased = 1.0 - (1.0 - progress).powi(3);
        let width =
            interpolate(start_size.width as f64, target_size.width as f64, eased).round() as u32;
        let height =
            interpolate(start_size.height as f64, target_size.height as f64, eased).round() as u32;
        let x =
            interpolate(start_position.x as f64, target_position.x as f64, eased).round() as i32;
        let y =
            interpolate(start_position.y as f64, target_position.y as f64, eased).round() as i32;

        window
            .set_position(tauri::PhysicalPosition::new(x, y))
            .map_err(|error| format!("could not position the workspace: {error}"))?;
        window
            .set_size(tauri::PhysicalSize::new(width, height))
            .map_err(|error| format!("could not size the workspace: {error}"))?;
        if step < STEPS {
            std::thread::sleep(FRAME_TIME);
        }
    }
    Ok(())
}

fn interpolate(start: f64, end: f64, progress: f64) -> f64 {
    start + (end - start) * progress
}

fn notify_recording_complete(app: &tauri::AppHandle, state: &State<AppState>, info: &DoneInfo) {
    if !state.15.lock().unwrap().notifications_enabled {
        return;
    }
    let saved_name = std::path::Path::new(&info.output_path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Kelios recording");
    let total_seconds = info.duration_s.max(0.0).round() as u64;
    let duration = format!("{:02}:{:02}", total_seconds / 60, total_seconds % 60);
    let body = if info.separate_media {
        format!(
            "Saved {} synchronized tracks in {saved_name} · {duration}",
            info.track_count
        )
    } else {
        format!("Saved {saved_name} · {duration}")
    };
    if let Err(err) = show_system_notification(app, "Recording complete", &body) {
        // Notification delivery is best-effort and must never turn a
        // successfully finalized recording into a reported failure.
        eprintln!("could not show recording notification: {err}");
    }
}

#[cfg(target_os = "windows")]
const KELIOS_APP_USER_MODEL_ID: &str = "com.s4lud.kelios";

#[cfg(target_os = "windows")]
fn register_windows_notification_identity() -> Result<(), String> {
    let key = windows_registry::CURRENT_USER
        .create(format!(
            r"SOFTWARE\Classes\AppUserModelId\{KELIOS_APP_USER_MODEL_ID}"
        ))
        .map_err(|err| err.to_string())?;
    key.set_string("DisplayName", "Kelios")
        .map_err(|err| err.to_string())?;
    key.set_string("IconBackgroundColor", "0")
        .map_err(|err| err.to_string())?;
    if let Ok(executable) = std::env::current_exe() {
        key.set_string("IconUri", executable.to_string_lossy())
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn show_system_notification(
    _app: &tauri::AppHandle,
    title: &str,
    body: &str,
) -> Result<(), String> {
    tauri_winrt_notification::Toast::new(KELIOS_APP_USER_MODEL_ID)
        .title(title)
        .text1(body)
        .show()
        .map_err(|err| err.to_string())
}

#[cfg(not(target_os = "windows"))]
fn show_system_notification(app: &tauri::AppHandle, title: &str, body: &str) -> Result<(), String> {
    app.notification()
        .builder()
        .title(title)
        .body(body)
        .show()
        .map_err(|err| err.to_string())
}

/// Keep the settings window out of the user's way and out of Alt+Tab/taskbar
/// while a recording is active. The dedicated capture-excluded controls remain
/// available, so the session can always be paused or stopped.
fn minimize_main_for_recording(app: &tauri::AppHandle, state: &State<AppState>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if dev_keep_main_visible() || !state.15.lock().unwrap().minimize_while_recording {
        let _ = window.set_skip_taskbar(false);
        let _ = window.show();
        return;
    }
    let _ = window.set_skip_taskbar(true);
    let _ = window.minimize();
}

/// Restore the normal application presence after every explicit stop,
/// including encoder failures surfaced while finalizing the recording.
fn restore_main_after_recording(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.set_skip_taskbar(false);
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

fn show_recording_controls(app: &tauri::AppHandle) -> bool {
    for label in ["camera-controls-menu", "microphone-controls-menu"] {
        if let Some(menu) = app.get_webview_window(label) {
            let _ = menu.hide();
        }
    }
    let Some(window) = app.get_webview_window("recording-controls") else {
        return false;
    };
    let _ = window.set_size(tauri::LogicalSize::new(456.0, 64.0));
    let monitor = app
        .get_webview_window("main")
        .and_then(|main| main.current_monitor().ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| app.primary_monitor().ok().flatten());
    let (x, y, width, height) = monitor
        .as_ref()
        .map(|monitor| {
            let work_area = monitor.work_area();
            (
                work_area.position.x,
                work_area.position.y,
                work_area.size.width,
                work_area.size.height,
            )
        })
        .unwrap_or_else(work_area);
    let control_size = window
        .outer_size()
        .unwrap_or_else(|_| tauri::PhysicalSize::new(300, 64));
    let _ = window.set_position(tauri::PhysicalPosition::new(
        x + (width as i32 - control_size.width as i32) / 2,
        y + height as i32 - control_size.height as i32 - 24,
    ));
    // Keep the transparent confirmation host composited while recording. Its
    // content remains hidden and click-through until requested, avoiding a
    // stale-frame flash from repeatedly showing the native webview.
    if let Some(confirmation) = app.get_webview_window("recording-delete-confirmation") {
        configure_floating_window(&confirmation);
        set_window_capture_excluded(&confirmation, true);
        let _ = confirmation.eval(
            "document.getElementById('recording-delete-confirmation')?.classList.remove('open')",
        );
        let _ = confirmation.set_ignore_cursor_events(true);
        let _ = confirmation.show();
        let _ = confirmation.set_always_on_top(true);
    }
    set_window_capture_excluded(&window, true);
    if window.show().is_err(){return false;}
    let _ = window.set_always_on_top(true);
    keep_recording_toolbar_visible(&window);
    window.is_visible().unwrap_or(false)
}

/// Places the live recording monitor on a different physical display when
/// one is available. On a single-display setup it becomes a compact floating
/// window in the capture monitor's work area.
fn show_recording_preview(app: &tauri::AppHandle, target_bounds: (i32, i32, u32, u32)) {
    let Some(window) = app.get_webview_window("recording-preview") else {
        return;
    };
    let monitors = app.available_monitors().unwrap_or_default();
    let target_center = (
        i64::from(target_bounds.0) + i64::from(target_bounds.2) / 2,
        i64::from(target_bounds.1) + i64::from(target_bounds.3) / 2,
    );
    let target_monitor = monitors.iter().position(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        target_center.0 >= i64::from(position.x)
            && target_center.1 >= i64::from(position.y)
            && target_center.0 < i64::from(position.x) + i64::from(size.width)
            && target_center.1 < i64::from(position.y) + i64::from(size.height)
    });
    let secondary = if monitors.len() > 1 {
        monitors
            .iter()
            .enumerate()
            .find(|(index, _)| Some(*index) != target_monitor)
            .map(|(_, monitor)| monitor)
    } else {
        None
    };

    if let Some(monitor) = secondary {
        let position = monitor.position();
        let size = monitor.size();
        let _ = window.set_position(tauri::PhysicalPosition::new(position.x, position.y));
        let _ = window.set_size(tauri::PhysicalSize::new(size.width, size.height));
    } else {
        let monitor = target_monitor
            .and_then(|index| monitors.get(index))
            .or_else(|| monitors.first());
        let (x, y, available_width, available_height) = monitor
            .map(|monitor| {
                let work_area = monitor.work_area();
                (
                    work_area.position.x,
                    work_area.position.y,
                    work_area.size.width,
                    work_area.size.height,
                )
            })
            .unwrap_or_else(work_area);
        let width = 420u32.min(available_width.saturating_sub(48).max(1));
        let aspect = f64::from(target_bounds.2.max(1)) / f64::from(target_bounds.3.max(1));
        let height = ((f64::from(width) / aspect).round() as u32)
            .clamp(1, available_height.saturating_sub(48).max(1));
        let _ = window.set_size(tauri::PhysicalSize::new(width, height));
        let _ = window.set_position(tauri::PhysicalPosition::new(
            x + available_width.saturating_sub(width).saturating_sub(24) as i32,
            y + available_height.saturating_sub(height).min(24) as i32,
        ));
    }
    configure_floating_window(&window);
    if !set_window_capture_excluded(&window, true) {
        let _ = window.hide();
        eprintln!("recording preview disabled because capture exclusion is unavailable");
        return;
    }
    let _ = window.show();
}

fn hide_recording_preview(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("recording-preview") {
        let _ = window.hide();
    }
}
