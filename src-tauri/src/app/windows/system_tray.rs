use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

const TRAY_OPEN_ID: &str = "open";
const TRAY_EXIT_ID: &str = "exit";

static APPLICATION_EXIT_REQUESTED: AtomicBool = AtomicBool::new(false);

fn install_system_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, TRAY_OPEN_ID, "Open", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, TRAY_EXIT_ID, "Exit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &exit])?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("Kelios")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            TRAY_OPEN_ID => restore_primary_window(app),
            TRAY_EXIT_ID => quit_application(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                restore_primary_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

fn hide_main_window(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    window.hide()
}

fn application_exit_requested() -> bool {
    APPLICATION_EXIT_REQUESTED.load(Ordering::Acquire)
}

fn quit_application(app: &tauri::AppHandle) {
    if APPLICATION_EXIT_REQUESTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let state: State<AppState> = app.state();
    let recording = state.0.lock().unwrap().take();
    if let Some(recording) = recording {
        let _ = recording.stop();
    }
    state.2.lock().unwrap().pause();
    state.11.lock().unwrap().pause();
    if let Some(export) = state.14.lock().unwrap().as_ref() {
        export.cancel.store(true, Ordering::Release);
    }
    stop_preview_inner(&state);
    live_transcript::shutdown();
    app.exit(0);
}
