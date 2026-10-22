#[cfg(windows)]
#[derive(Default)]
struct NativeAuxPreview {
    generation: u64,
    host: Option<kelios_capture::GpuPreviewHost>,
}
#[cfg(windows)]
fn native_aux_previews() -> &'static Mutex<std::collections::HashMap<String, NativeAuxPreview>> {
    static HOSTS: std::sync::OnceLock<Mutex<std::collections::HashMap<String, NativeAuxPreview>>> =
        std::sync::OnceLock::new();
    HOSTS.get_or_init(|| Mutex::new(Default::default()))
}
fn native_aux_caller(window: &tauri::WebviewWindow) -> bool {
    cfg!(windows)
        && matches!(window.label(), "cam-bubble" | "recording-preview")
        && window
            .url()
            .is_ok_and(|url| editor_proposal_origin_allowed(&url, cfg!(debug_assertions)))
}
#[tauri::command]
async fn start_native_aux_preview(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
) -> OpResult<()> {
    if !native_aux_caller(&window) {
        return OpResult::err("trusted preview window required");
    }
    #[cfg(windows)]
    {
        let label = window.label().to_owned();
        let hwnd = match window.hwnd() {
            Ok(hwnd) => hwnd.0 as isize,
            Err(_) => return OpResult::err("Preview window unavailable."),
        };
        let (generation, previous) = {
            let mut hosts = native_aux_previews().lock().unwrap();
            let entry = hosts.entry(label.clone()).or_default();
            entry.generation = entry.generation.wrapping_add(1);
            (entry.generation, entry.host.take())
        };
        match tauri::async_runtime::spawn_blocking(move || {
            drop(previous);
            let feed_label = label.clone();
            let feed: kelios_capture::GpuPreviewFeed = Arc::new(move |_| {
                let state: State<AppState> = app.state();
                if feed_label == "cam-bubble" {
                    let slot = state.1.lock().unwrap().as_ref().map(|p| p.slot.clone())?;
                    let frame = slot.lock().unwrap().clone()?;
                    Some(kelios_capture::GpuPreviewPixels {
                        data: frame.data,
                        width: frame.width,
                        height: frame.height,
                        sequence: frame.sequence,
                        rgba: false,
                        preserve_alpha:true,
                        retain_idle: false,
                    })
                } else {
                    let slot = state
                        .0
                        .lock()
                        .unwrap()
                        .as_ref()
                        .filter(|h| h.live_preview_enabled())
                        .map(|h| h.preview.clone())?;
                    let frame = slot.lock().unwrap().clone()?;
                    Some(kelios_capture::GpuPreviewPixels {
                        data: frame.data,
                        width: frame.width,
                        height: frame.height,
                        sequence: frame.sequence,
                        rgba: !frame.bgra,
                        preserve_alpha:false,
                        retain_idle: true,
                    })
                }
            });
            let host = kelios_capture::GpuPreviewHost::start_with_feed(hwnd, feed)
                .map_err(|_| "Native GPU preview unavailable.")?;
            let mut hosts = native_aux_previews().lock().unwrap();
            let entry = hosts.entry(label).or_default();
            if entry.generation == generation {
                entry.host = Some(host);
            } else {
                drop(host);
            }
            Ok::<_, &'static str>(())
        })
        .await
        {
            Ok(Ok(())) => OpResult::ok(()),
            Ok(Err(error)) => OpResult::err(error),
            Err(_) => OpResult::err("Native preview worker failed."),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, window);
        OpResult::err("Native live previews are Windows-only.")
    }
}

#[tauri::command]
fn sync_native_aux_preview(
    tile: Option<NativePreviewRect>,
    window: tauri::WebviewWindow,
) -> OpResult<i8> {
    if !native_aux_caller(&window) {
        return OpResult::err("trusted preview window required");
    }
    #[cfg(windows)]
    {
        let hosts = native_aux_previews().lock().unwrap();
        let Some(host) = hosts.get(window.label()).and_then(|h| h.host.as_ref()) else {
            return OpResult::ok(-1);
        };
        if !window.is_visible().unwrap_or(false) || tile.is_none() {
            host.update(Vec::new());
            return OpResult::ok(0);
        }
        let t = tile.unwrap();
        let bounds = match window.inner_size() {
            Ok(bounds) => bounds,
            Err(_) => return OpResult::err("Preview bounds unavailable."),
        };
        if [
            t.x, t.y, t.width, t.height, t.left, t.top, t.right, t.bottom, t.radius_x, t.radius_y,
        ]
        .iter()
        .any(|v| !v.is_finite() || v.abs() > 32768.0)
            || t.width <= 0.0
            || t.height <= 0.0
            || t.left < 0.0
            || t.top < 0.0
            || t.right > t.width
            || t.bottom > t.height
            || t.radius_x < 0.0
            || t.radius_y < 0.0
        {
            return OpResult::err("Invalid preview geometry.");
        }
        let left = t.left.max(-t.x);
        let top = t.top.max(-t.y);
        let right = t.right.min(bounds.width as f32 - t.x);
        let bottom = t.bottom.min(bounds.height as f32 - t.y);
        if left >= right || top >= bottom {
            host.update(Vec::new());
            return OpResult::ok(0);
        }
        let id = window.label().to_owned();
        let result = host.update(vec![kelios_capture::GpuPreviewTile {
            id: id.clone(),
            x: t.x,
            y: t.y,
            width: t.width,
            height: t.height,
            left,
            top,
            right,
            bottom,
            cover: t.cover,
            radius_x: t.radius_x.min((right - left) / 2.0),
            radius_y: t.radius_y.min((bottom - top) / 2.0),
        }]);
        OpResult::ok(result.get(&id).copied().unwrap_or(0))
    }
    #[cfg(not(windows))]
    {
        let _ = (tile, window);
        OpResult::err("Native live previews are Windows-only.")
    }
}

#[tauri::command]
async fn stop_native_aux_preview(window: tauri::WebviewWindow) -> OpResult<()> {
    if !native_aux_caller(&window) {
        return OpResult::err("trusted preview window required");
    }
    #[cfg(windows)]
    {
        let label = window.label().to_owned();
        let old = {
            let mut hosts = native_aux_previews().lock().unwrap();
            let entry = hosts.entry(label).or_default();
            entry.generation = entry.generation.wrapping_add(1);
            entry.host.take()
        };
        let _ = tauri::async_runtime::spawn_blocking(move || drop(old)).await;
    }
    OpResult::ok(())
}
