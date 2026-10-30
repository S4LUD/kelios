#[cfg(debug_assertions)]
fn install_dev_page_reloader(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        // Configured WebViews may finish Dioxus's temporary page before Tauri's
        // setup hook runs. Retry injection briefly so warm native builds cannot
        // strand a window on that page while the WASM client finishes building.
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            for label in [
                "main",
                "cam-bubble",
                "countdown-overlay",
                "recording-controls",
                "recording-delete-confirmation",
                "recording-preview",
                "annotation-overlay",
                "teleprompter",
                "live-transcript",
            ] {
                if let Some(window) = app.get_webview_window(label) {
                    let _ = window.eval(include_str!("dev_page_reload.js"));
                }
            }
        }
    });
}

#[cfg(not(debug_assertions))]
fn install_dev_page_reloader(_app: tauri::AppHandle) {}
