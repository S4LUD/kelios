#[cfg(windows)]
struct NativeSourcePreviewService {
    allowed: std::collections::HashSet<String>,
    host: kelios_capture::GpuPreviewHost,
}
#[cfg(windows)]
fn native_source_preview_service() -> &'static Mutex<Option<NativeSourcePreviewService>> {
    static SERVICE: std::sync::OnceLock<Mutex<Option<NativeSourcePreviewService>>> =
        std::sync::OnceLock::new();
    SERVICE.get_or_init(|| Mutex::new(None))
}
#[cfg(windows)]
fn start_native_source_previews(ids: Vec<String>, window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted main window required");
    }
    let _lifecycle = live_preview_lifecycle().lock().unwrap();
    stop_capture_previews_without_lifecycle_lock();
    let allowed = ids
        .into_iter()
        .filter(|id| !id.is_empty())
        .collect::<std::collections::HashSet<_>>();
    if allowed.len() > 256 {
        return OpResult::err("Too many capture sources.");
    }
    if allowed.is_empty() {
        return OpResult::ok(());
    }
    let hwnd = match window.hwnd() {
        Ok(hwnd) => hwnd.0 as isize,
        Err(_) => return OpResult::err("Native preview window unavailable."),
    };
    match kelios_capture::GpuPreviewHost::start(hwnd) {
        Ok(host) => {
            *native_source_preview_service().lock().unwrap() =
                Some(NativeSourcePreviewService { allowed, host });
            OpResult::ok(())
        }
        Err(_) => {
            OpResult::err("Could not start native GPU previews. Check graphics-driver support.")
        }
    }
}
#[tauri::command]
fn get_source_preview_mode() -> &'static str {
    if cfg!(windows) {
        "gpu"
    } else {
        "cpu"
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativePreviewRect {
    id: String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    #[serde(default)]
    cover: bool,
    #[serde(default)]
    radius_x: f32,
    #[serde(default)]
    radius_y: f32,
}
#[tauri::command]
fn sync_gpu_source_previews(
    tiles: Vec<NativePreviewRect>,
    window: tauri::WebviewWindow,
) -> OpResult<std::collections::HashMap<String, i8>> {
    #[cfg(windows)]
    {
        if !editor_proposal_caller_allowed(&window) {
            return OpResult::err("trusted main window required");
        }
        if tiles.len() > 256 {
            return OpResult::err("Too many preview rectangles.");
        }
        let guard = native_source_preview_service().lock().unwrap();
        let Some(service) = guard.as_ref() else {
            return OpResult::ok(Default::default());
        };
        let bounds = match window.inner_size() {
            Ok(size) => size,
            Err(_) => return OpResult::err("Preview bounds unavailable."),
        };
        let mut accepted = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for t in tiles {
            if !service.allowed.contains(&t.id) || !seen.insert(t.id.clone()) {
                continue;
            }
            if [
                t.x, t.y, t.width, t.height, t.left, t.top, t.right, t.bottom,
            ]
            .iter()
            .any(|n| !n.is_finite() || n.abs() > 32768.0)
                || t.width <= 0.0
                || t.height <= 0.0
                || t.left < 0.0
                || t.top < 0.0
                || t.right > t.width
                || t.bottom > t.height
            {
                return OpResult::err("Invalid preview geometry.");
            }
            let left = t.left.max(-t.x);
            let top = t.top.max(-t.y);
            let right = t.right.min(bounds.width as f32 - t.x);
            let bottom = t.bottom.min(bounds.height as f32 - t.y);
            if left >= right || top >= bottom {
                continue;
            }
            accepted.push(kelios_capture::GpuPreviewTile {
                id: t.id,
                x: t.x,
                y: t.y,
                width: t.width,
                height: t.height,
                left,
                top,
                right,
                bottom,
                cover: false,
                radius_x: 0.0,
                radius_y: 0.0,
            });
        }
        OpResult::ok(service.host.update(accepted))
    }
    #[cfg(not(windows))]
    {
        let _ = (tiles, window);
        OpResult::err("Native GPU preview renderer is Windows-only.")
    }
}
