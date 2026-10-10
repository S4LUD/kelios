#[cfg(windows)]
// Present() success does not prove the below-WebView composition target is
// visible. Keep the working WebView GPU video authoritative until this path
// passes real Windows visual acceptance (including first open and paused idle).
const NATIVE_EDITOR_UNDERLAY_VERIFIED: bool = false;
#[cfg(windows)]
#[derive(Default)]
struct NativeEditorPreview {
    generation: u64,
    host: Option<kelios_capture::GpuPreviewHost>,
    control: Option<kelios_capture::GpuMediaControl>,
}
#[cfg(windows)]
fn native_editor_preview() -> &'static Mutex<NativeEditorPreview> {
    static HOST: std::sync::OnceLock<Mutex<NativeEditorPreview>> = std::sync::OnceLock::new();
    HOST.get_or_init(|| Mutex::new(Default::default()))
}
#[tauri::command]
async fn start_native_editor_preview(window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    #[cfg(windows)]
    {
        if !NATIVE_EDITOR_UNDERLAY_VERIFIED {
            return OpResult::err("Native editor composition is not verified; retaining browser GPU preview.");
        }
        let hwnd = match window.hwnd() {
            Ok(h) => h.0 as isize,
            Err(_) => return OpResult::err("Native editor window unavailable."),
        };
        if window
            .set_background_color(Some(tauri::window::Color(0, 0, 0, 0)))
            .is_err()
        {
            return OpResult::err("Transparent native video layer unavailable.");
        }
        let (generation, old) = {
            let mut h = native_editor_preview().lock().unwrap();
            h.generation = h.generation.wrapping_add(1);
            (h.generation, h.host.take())
        };
        match tauri::async_runtime::spawn_blocking(move || {
            drop(old);
            let control = Arc::new(Mutex::new(None));
            let host = kelios_capture::GpuPreviewHost::start_with_media(hwnd, control.clone())
                .map_err(|_| "Native editor renderer unavailable.")?;
            let mut h = native_editor_preview().lock().unwrap();
            if h.generation == generation {
                h.host = Some(host);
                h.control = Some(control);
            }
            Ok::<_, &'static str>(())
        })
        .await
        {
            Ok(Ok(())) => OpResult::ok(()),
            _ => OpResult::err("Native editor renderer unavailable."),
        }
    }
    #[cfg(not(windows))]
    {
        OpResult::err("Native editor renderer is Windows-only.")
    }
}

#[tauri::command]
fn sync_native_editor_preview(
    clip_id: Option<String>,
    expected_revision: Option<EditorRevision>,
    source_seconds: f64,
    playing: bool,
    tile: Option<NativePreviewRect>,
    stage: Option<NativePreviewRect>,
    opacity: f32,
    seek_serial:Option<u64>,
    state: State<AppState>,
    window: tauri::WebviewWindow,
) -> OpResult<i8> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    #[cfg(windows)]
    {
        let h = native_editor_preview().lock().unwrap();
        let (Some(host), Some(control)) = (h.host.as_ref(), h.control.as_ref()) else {
            return OpResult::ok(-1);
        };
        let clear = || {
            *control.lock().unwrap() = None;
            host.update(Vec::new());
        };
        let (Some(id), Some(expected), Some(tile), Some(stage)) =
            (clip_id, expected_revision, tile, stage)
        else {
            clear();
            return OpResult::ok(0);
        };
        if !source_seconds.is_finite() || !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
            clear();
            return OpResult::err("Invalid native playback state.");
        }
        let session = state.10.lock().unwrap();
        let Some(session) = session.as_ref() else {
            clear();
            return OpResult::ok(0);
        };
        if expected.require_current(&session.edit_revision).is_err() {
            clear();
            return OpResult::ok(0);
        }
        let clip = session
            .project
            .tracks
            .iter()
            .filter(|t| {
                matches!(
                    t.kind,
                    kelios_project::TrackKind::Screen
                        | kelios_project::TrackKind::Media
                        | kelios_project::TrackKind::Stickers
                )
            })
            .flat_map(|t| t.clips.iter())
            .find(|c| c.id == id);
        let Some(clip) = clip else {
            clear();
            return OpResult::ok(0);
        };
        if !session
            .project
            .assets
            .iter()
            .any(|a| a.id == clip.asset_id && a.kind == kelios_project::AssetKind::Video)
        {
            clear();
            return OpResult::ok(2);
        }
        let Some(asset) = session
            .asset_paths
            .iter()
            .find(|a| a.asset_id == clip.asset_id)
        else {
            clear();
            return OpResult::ok(-1);
        };
        let path = match Path::new(&asset.path).canonicalize() {
            Ok(p) if p.is_file() => p,
            _ => {
                clear();
                return OpResult::ok(-1);
            }
        };
        let source = match reqwest::Url::from_file_path(path) {
            Ok(p) => p.to_string(),
            Err(_) => {
                clear();
                return OpResult::ok(-1);
            }
        };
        let timebase = f64::from(session.project.timebase.ticks_per_second);
        let start = clip.source_start_ticks as f64 / timebase;
        let end = start + clip.source_duration_ticks() as f64 / timebase;
        let bounds = match window.inner_size() {
            Ok(b) => b,
            Err(_) => {
                clear();
                return OpResult::ok(0);
            }
        };
        let geometry = |r: NativePreviewRect| -> Option<kelios_capture::GpuPreviewTile> {
            if [
                r.x, r.y, r.width, r.height, r.left, r.top, r.right, r.bottom, r.radius_x,
                r.radius_y,
            ]
            .iter()
            .any(|n| !n.is_finite() || n.abs() > 32768.0)
                || r.width <= 0.0
                || r.height <= 0.0
                || r.left < 0.0
                || r.top < 0.0
                || r.right > r.width
                || r.bottom > r.height
                || r.radius_x < 0.0
                || r.radius_y < 0.0
            {
                return None;
            }
            let left = r.left.max(-r.x);
            let top = r.top.max(-r.y);
            let right = r.right.min(bounds.width as f32 - r.x);
            let bottom = r.bottom.min(bounds.height as f32 - r.y);
            if left >= right || top >= bottom {
                return None;
            }
            Some(kelios_capture::GpuPreviewTile {
                id: "editor".into(),
                x: r.x,
                y: r.y,
                width: r.width,
                height: r.height,
                left,
                top,
                right,
                bottom,
                cover: false,
                radius_x: r.radius_x.min((right - left) / 2.0),
                radius_y: r.radius_y.min((bottom - top) / 2.0),
            })
        };
        let (Some(tile), Some(stage)) = (geometry(tile), geometry(stage)) else {
            clear();
            return OpResult::ok(0);
        };
        let binding = format!("{}:{}:{}", expected.session_id, expected.revision, id);
        let seek_serial=seek_serial.unwrap_or(0);
        let pending = {
            let mut current = control.lock().unwrap();
            let pending = current.as_ref().is_none_or(|old| {
                old.binding != binding || old.seek_serial!=seek_serial
            });
            *current = Some(kelios_capture::GpuMediaCommand {
                binding,
                seek_serial,
                source,
                seconds: source_seconds.clamp(start, end),
                end_seconds: end,
                rate: clip.source_duration_ticks() as f64 / clip.duration_ticks.max(1) as f64,
                playing,
                opacity,
                updated: std::time::Instant::now(),
                stage,
            });
            pending
        };
        let result = host.update(vec![tile]);
        OpResult::ok(if pending {
            0
        } else {
            result.get("editor").copied().unwrap_or(0)
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (
            clip_id,
            expected_revision,
            source_seconds,
            playing,
            tile,
            stage,
            opacity,
            seek_serial,
            state,
        );
        OpResult::ok(2)
    }
}
#[tauri::command]
async fn stop_native_editor_preview(window: tauri::WebviewWindow) -> OpResult<()> {
    if !editor_proposal_caller_allowed(&window) {
        return OpResult::err("trusted editor required");
    }
    #[cfg(windows)]
    {
        let old = {
            let mut h = native_editor_preview().lock().unwrap();
            h.generation = h.generation.wrapping_add(1);
            h.control = None;
            h.host.take()
        };
        let _ = tauri::async_runtime::spawn_blocking(move || drop(old)).await;
        window
            .set_background_color(Some(tauri::window::Color(25, 27, 39, 255)))
            .ok();
    }
    OpResult::ok(())
}
