use std::{
    sync::OnceLock,
    time::{Duration, Instant},
};

const MINIMUM_SPLASH_DURATION: Duration = Duration::from_millis(1_500);
const STARTUP_FALLBACK_DELAY: Duration = Duration::from_secs(15);

static STARTUP_BEGAN: OnceLock<Instant> = OnceLock::new();
static STARTUP_FINISH_SCHEDULED: AtomicBool = AtomicBool::new(false);
static STARTUP_COMPLETE: AtomicBool = AtomicBool::new(false);

fn install_startup_fallback(app: tauri::AppHandle) {
    STARTUP_BEGAN.get_or_init(Instant::now);
    std::thread::spawn(move || {
        std::thread::sleep(STARTUP_FALLBACK_DELAY);
        if STARTUP_COMPLETE.load(Ordering::Acquire) {
            return;
        }
        let fallback_app = app.clone();
        let _ = app.run_on_main_thread(move || finish_startup(&fallback_app));
    });
}

#[tauri::command]
fn complete_startup(window: tauri::WebviewWindow) -> OpResult<()> {
    if let Err(error) = require_main_window(&window) {
        return error;
    }
    schedule_startup_completion(window.app_handle().clone());
    OpResult::ok(())
}

fn schedule_startup_completion(app: tauri::AppHandle) {
    if STARTUP_COMPLETE.load(Ordering::Acquire)
        || STARTUP_FINISH_SCHEDULED.swap(true, Ordering::AcqRel)
    {
        return;
    }
    let remaining = MINIMUM_SPLASH_DURATION.saturating_sub(
        STARTUP_BEGAN
            .get()
            .map_or(Duration::ZERO, Instant::elapsed),
    );
    if remaining.is_zero() {
        finish_startup(&app);
        return;
    }

    std::thread::spawn(move || {
        std::thread::sleep(remaining);
        let completion_app = app.clone();
        let _ = app.run_on_main_thread(move || finish_startup(&completion_app));
    });
}

fn finish_startup(app: &tauri::AppHandle) {
    if STARTUP_COMPLETE.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_skip_taskbar(false);
        let _ = main.show();
        let _ = main.set_focus();
    }
    if let Some(splash) = app.get_webview_window("splashscreen") {
        let _ = splash.close();
    }
}

fn restore_primary_window(app: &tauri::AppHandle) {
    if !STARTUP_COMPLETE.load(Ordering::Acquire) {
        if let Some(splash) = app.get_webview_window("splashscreen") {
            let _ = splash.show();
            let _ = splash.set_focus();
        }
        return;
    }
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.set_skip_taskbar(false);
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}
