#[derive(Default, Clone)]
struct AnnotationInputMode {
    generation: u64,
    drawing: bool,
    regions: Vec<[f64; 4]>,
}

impl AnnotationInputMode {
    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.drawing = false;
        self.regions.clear();
    }
    fn apply_report(&mut self, generation: u64, active: bool, drawing: bool, regions: Vec<[f64; 4]>) -> bool {
        if generation != self.generation || !active { return false; }
        self.drawing = drawing;
        self.regions = regions;
        true
    }
}

static ANNOTATION_INPUT_MODE: Mutex<AnnotationInputMode> = Mutex::new(AnnotationInputMode { generation: 0, drawing: false, regions: Vec::new() });
static ANNOTATION_INPUT_WORKER: AtomicBool = AtomicBool::new(false);
static ANNOTATION_TOOLBAR_CURSOR_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static OTHER_RECORDING_CURSOR_SUPPRESSED: AtomicBool = AtomicBool::new(false);

fn set_other_recording_cursor_suppressed(handle: &EngineHandle, suppressed: bool) {
    OTHER_RECORDING_CURSOR_SUPPRESSED.store(suppressed, Ordering::Release);
    handle.set_cursor_suppressed(suppressed || ANNOTATION_TOOLBAR_CURSOR_SUPPRESSED.load(Ordering::Acquire));
}

fn reset_annotation_input() {
    ANNOTATION_TOOLBAR_CURSOR_SUPPRESSED.store(false, Ordering::Release);
    let mut input = ANNOTATION_INPUT_MODE.lock().unwrap_or_else(|e| e.into_inner());
    input.reset();
}

fn annotation_region_contains(regions: &[[f64; 4]], x: f64, y: f64) -> bool {
    regions.iter().any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3])
}

#[cfg(test)]
mod annotation_input_tests {
    use super::*;
    #[test]
    fn closed_or_reopened_toolbar_rejects_stale_tool_activation() {
        let mut input = AnnotationInputMode::default();
        assert!(input.apply_report(0, true, true, vec![[10.0, 10.0, 100.0, 46.0]]));
        input.reset();
        assert!(!input.drawing);
        assert!(input.regions.is_empty());
        assert!(!input.apply_report(0, true, true, Vec::new()));
        assert!(!input.apply_report(1, false, true, Vec::new()));
        assert!(!input.drawing);
        assert!(input.apply_report(1, true, false, Vec::new()));
        assert!(input.apply_report(1, true, true, Vec::new()));
        input.reset();
        assert!(!input.apply_report(1, true, true, Vec::new()));
        assert!(!input.drawing);
    }
    #[test]
    fn toolbar_and_dropdown_hit_regions_exclude_the_desktop_and_drawings() {
        let regions = [[100.0, 20.0, 600.0, 46.0], [120.0, 70.0, 200.0, 150.0]];
        assert!(annotation_region_contains(&regions, 110.0, 30.0));
        assert!(annotation_region_contains(&regions, 200.0, 150.0));
        assert!(!annotation_region_contains(&regions, 900.0, 400.0));
        assert!(!annotation_region_contains(&regions, 99.0, 30.0));
        assert!(!annotation_region_contains(&regions, 700.0, 30.0));
        assert!(!annotation_region_contains(&[], 100.0, 20.0));
    }
}

// Keep desktop hit testing independent of WebView timer throttling when the
// user interacts with another app. Only the visible toolbar/popup captures
// input in Interact mode; drawings remain visible and capture-excluded.
fn start_annotation_input_worker(app: &tauri::AppHandle) {
    #[cfg(windows)]
    {
        if ANNOTATION_INPUT_WORKER.swap(true, Ordering::AcqRel) { return; }
        let app = app.clone();
        if let Err(error) = std::thread::Builder::new().name("kelios-drawing-input".into()).spawn(move || {
            use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
            let mut last_ignore = None;
            let mut last_suppressed = None;
            loop {
                let Some(window) = app.get_webview_window("annotation-overlay") else { break; };
                let active = app.state::<AppState>().13.load(Ordering::Acquire);
                let input = ANNOTATION_INPUT_MODE.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let mut pointer = POINT::default();
                let toolbar_hit = active && unsafe { GetCursorPos(&mut pointer) }.is_ok()
                    && window.outer_position().ok().is_some_and(|origin| {
                        let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
                        annotation_region_contains(&input.regions,
                            f64::from(pointer.x - origin.x) / scale, f64::from(pointer.y - origin.y) / scale)
                    });
                let ignore = !active || (!input.drawing && !toolbar_hit);
                if last_suppressed != Some((input.generation, toolbar_hit)) {
                    ANNOTATION_TOOLBAR_CURSOR_SUPPRESSED.store(toolbar_hit, Ordering::Release);
                    if let Some(handle) = app.state::<AppState>().0.lock().unwrap().as_ref() {
                        handle.set_cursor_suppressed(toolbar_hit || OTHER_RECORDING_CURSOR_SUPPRESSED.load(Ordering::Acquire));
                    }
                    last_suppressed = Some((input.generation, toolbar_hit));
                }
                if last_ignore != Some((input.generation, ignore)) {
                    if window.set_ignore_cursor_events(ignore).is_ok() { last_ignore = Some((input.generation, ignore)); }
                }
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
            ANNOTATION_INPUT_WORKER.store(false, Ordering::Release);
        }) {
            ANNOTATION_INPUT_WORKER.store(false, Ordering::Release);
            eprintln!("could not start drawing input worker: {error}");
        }
    }
}

#[tauri::command]
fn set_annotation_input_mode(generation: u64, drawing: bool, regions: Vec<[f64; 4]>,
    state: State<AppState>) -> OpResult<u64> {
    if regions.len() > 4 || regions.iter().any(|r| r.iter().any(|v| !v.is_finite()) || r[2] < 0.0 || r[3] < 0.0) {
        return OpResult::err("invalid drawing toolbar bounds");
    }
    let mut input = ANNOTATION_INPUT_MODE.lock().unwrap_or_else(|e| e.into_inner());
    if input.apply_report(generation, state.13.load(Ordering::Acquire), drawing, regions) {
        if let Some(handle) = state.0.lock().unwrap().as_ref() { handle.set_drawing_cursor(drawing); }
    }
    OpResult::ok(input.generation)
}

fn show_annotation_overlay(
    app: &tauri::AppHandle,
    state: &State<AppState>,
    host_bounds: (i32, i32, u32, u32),
    canvas_bounds: (i32, i32, u32, u32),
) {
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return;
    };
    state.13.store(false, Ordering::Release);
    reset_annotation_input();
    start_annotation_input_worker(app);
    OTHER_RECORDING_CURSOR_SUPPRESSED.store(false, Ordering::Release);
    let _ = window.set_position(tauri::PhysicalPosition::new(host_bounds.0, host_bounds.1));
    let _ = window.set_size(tauri::PhysicalSize::new(
        host_bounds.2.max(1),
        host_bounds.3.max(1),
    ));
    configure_floating_window(&window);
    if !require_window_capture_excluded(&window) {
        eprintln!("annotation overlay unavailable because capture exclusion failed");
        return;
    }
    let scale = window.scale_factor().unwrap_or(1.0).max(0.5);
    let canvas_x = f64::from(canvas_bounds.0 - host_bounds.0) / scale;
    let canvas_y = f64::from(canvas_bounds.1 - host_bounds.1) / scale;
    let canvas_width = f64::from(canvas_bounds.2.max(1)) / scale;
    let canvas_height = f64::from(canvas_bounds.3.max(1)) / scale;
    let host_width = f64::from(host_bounds.2.max(1)) / scale;
    let host_height = f64::from(host_bounds.3.max(1)) / scale;
    const TOOLBAR_GAP: f64 = 12.0;
    const TOOLBAR_HEIGHT: f64 = 46.0;
    let toolbar_top = if canvas_y >= TOOLBAR_HEIGHT + TOOLBAR_GAP {
        canvas_y - TOOLBAR_HEIGHT - TOOLBAR_GAP
    } else if host_height - (canvas_y + canvas_height) >= TOOLBAR_HEIGHT + TOOLBAR_GAP {
        canvas_y + canvas_height + TOOLBAR_GAP
    } else {
        18.0
    };
    // Keep the full tool palette visible even when the selected area hugs a
    // display edge. Its vertical position still follows the selected area.
    let toolbar_left = host_width / 2.0;
    let layout_script = format!(
        "document.documentElement.style.setProperty('--annotation-canvas-x','{canvas_x}px');\
         document.documentElement.style.setProperty('--annotation-canvas-y','{canvas_y}px');\
         document.documentElement.style.setProperty('--annotation-canvas-width','{canvas_width}px');\
         document.documentElement.style.setProperty('--annotation-canvas-height','{canvas_height}px');\
         document.documentElement.style.setProperty('--annotation-toolbar-top','{toolbar_top}px');\
         document.documentElement.style.setProperty('--annotation-toolbar-left','{toolbar_left}px');"
    );
    let _ = window.eval(&layout_script);
    let _ = window.set_ignore_cursor_events(true);
    // Avoid keeping a monitor-sized transparent WebView in the compositor
    // until the presenter actually opens the drawing tools.
    let _ = window.hide();
}

fn hide_annotation_overlay(app: &tauri::AppHandle, state: &State<AppState>) {
    state.13.store(false, Ordering::Release);
    reset_annotation_input();
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(false);
        handle.set_cursor_suppressed(OTHER_RECORDING_CURSOR_SUPPRESSED.load(Ordering::Acquire));
    }
    if let Some(window) = app.get_webview_window("annotation-overlay") {
        let _ = window.set_ignore_cursor_events(true);
        let _ = window.hide();
    }
}

#[tauri::command]
fn toggle_annotation_mode(app: tauri::AppHandle, state: State<AppState>) -> OpResult<bool> {
    #[cfg(windows)]
    if !ANNOTATION_INPUT_WORKER.load(Ordering::Acquire) {
        return OpResult::err("drawing input service is unavailable");
    }
    if state.0.lock().unwrap().is_none() {
        return OpResult::err("annotations are available only while recording");
    }
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return OpResult::err("annotation overlay is unavailable");
    };
    let active = !state.13.load(Ordering::Acquire);
    if let Err(error) = window.set_ignore_cursor_events(true) {
        return OpResult::err(format!("could not change annotation input mode: {error}"));
    }
    reset_annotation_input();
    state.13.store(active, Ordering::Release);
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(false);
    }
    if active {
        let _ = window.show();
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.eval("document.getElementById('annotation-root')?.focus()");
    } else if !state
        .0
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(EngineHandle::annotations_visible)
    {
        let _ = window.hide();
    }
    if !active {
        if let Some(handle) = state.0.lock().unwrap().as_ref() {
            handle.set_cursor_suppressed(OTHER_RECORDING_CURSOR_SUPPRESSED.load(Ordering::Acquire));
        }
    }
    OpResult::ok(active)
}

#[tauri::command]
fn close_annotation_mode(app: tauri::AppHandle, state: State<AppState>) -> OpResult<()> {
    state.13.store(false, Ordering::Release);
    reset_annotation_input();
    if let Some(handle) = state.0.lock().unwrap().as_ref() {
        handle.set_drawing_cursor(false);
        handle.set_cursor_suppressed(OTHER_RECORDING_CURSOR_SUPPRESSED.load(Ordering::Acquire));
    }
    let Some(window) = app.get_webview_window("annotation-overlay") else {
        return OpResult::err("annotation overlay is unavailable");
    };
    match window.set_ignore_cursor_events(true) {
        Ok(()) => {
            if !state
                .0
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(EngineHandle::annotations_visible)
            {
                let _ = window.hide();
            }
            OpResult::ok(())
        }
        Err(error) => OpResult::err(format!("could not close annotation mode: {error}")),
    }
}

#[tauri::command]
fn set_annotation_scene(
    scene: kelios_project::AnnotationScene,
    committed: bool,
    app: tauri::AppHandle,
    state: State<AppState>,
) -> OpResult<()> {
    let empty = scene.strokes.is_empty();
    let guard = state.0.lock().unwrap();
    let Some(handle) = guard.as_ref() else {
        return OpResult::err("not recording");
    };
    match handle.replace_annotations(scene, committed) {
        Ok(()) => {
            drop(guard);
            if empty && !state.13.load(Ordering::Acquire) {
                if let Some(window) = app.get_webview_window("annotation-overlay") {
                    let _ = window.hide();
                }
            }
            OpResult::ok(())
        }
        Err(error) => OpResult::err(format!("invalid annotation scene: {error}")),
    }
}

#[tauri::command]
fn set_recording_cursor_suppressed(
    suppressed: bool,
    state: State<AppState>,
) -> OpResult<()> {
    let guard = state.0.lock().unwrap();
    let Some(handle) = guard.as_ref() else {
        return OpResult::err("not recording");
    };
    set_other_recording_cursor_suppressed(handle, suppressed);
    OpResult::ok(())
}
