const LIVE_PREVIEW_WIDTH: u32 = 320;
const LIVE_PREVIEW_HEIGHT: u32 = 180;
const MAX_LIVE_PREVIEW_SOURCES: usize = 24;

struct LivePreviewRuntime {
    stop: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

#[derive(Default)]
struct LivePreviewService {
    runtime: Option<LivePreviewRuntime>,
    frames: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
}

struct LivePreviewSession {
    id: String,
    receiver: crossbeam_channel::Receiver<kelios_capture::CapturedFrame>,
    handle: kelios_capture::CaptureHandle,
}

fn live_preview_service() -> &'static Mutex<LivePreviewService> {
    static SERVICE: std::sync::OnceLock<Mutex<LivePreviewService>> = std::sync::OnceLock::new();
    SERVICE.get_or_init(|| Mutex::new(LivePreviewService::default()))
}

fn live_preview_lifecycle() -> &'static Mutex<()> {
    static LIFECYCLE: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    LIFECYCLE.get_or_init(|| Mutex::new(()))
}

#[tauri::command]
async fn start_capture_previews(ids: Vec<String>) -> Result<OpResult<()>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _lifecycle = live_preview_lifecycle()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut unique = Vec::with_capacity(ids.len().min(MAX_LIVE_PREVIEW_SOURCES));
        for id in ids {
            if !id.is_empty()
                && unique.len() < MAX_LIVE_PREVIEW_SOURCES
                && !unique.contains(&id)
            {
                unique.push(id);
            }
        }

        let previous = {
            let mut service = live_preview_service()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            service.runtime.take()
        };
        stop_live_preview_runtime(previous);
        live_preview_service()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();

        if unique.is_empty() {
            return OpResult::ok(());
        }

        let stop = Arc::new(AtomicBool::new(false));
        let frames = {
            live_preview_service()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .frames
                .clone()
        };
        let preview_fps = live_preview_fps(unique.len());
        let worker_stop = stop.clone();
        let worker = match std::thread::Builder::new()
            .name(String::from("kelios-source-previews"))
            .spawn(move || run_live_preview_service(unique, preview_fps, worker_stop, frames))
        {
            Ok(worker) => worker,
            Err(error) => return OpResult::err(format!("could not start live previews: {error}")),
        };

        live_preview_service()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .runtime = Some(LivePreviewRuntime { stop, worker });
        OpResult::ok(())
    })
    .await
    .map_err(|error| format!("live preview service did not start: {error}"))
}

#[tauri::command]
async fn stop_capture_previews() -> Result<OpResult<()>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        stop_capture_previews_now();
        OpResult::ok(())
    })
    .await
    .map_err(|error| format!("live preview service did not stop: {error}"))
}

fn stop_capture_previews_now() {
    let _lifecycle = live_preview_lifecycle()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    stop_capture_previews_without_lifecycle_lock();
}

fn stop_capture_previews_without_lifecycle_lock() {
    let runtime = live_preview_service()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .runtime
        .take();
    stop_live_preview_runtime(runtime);
    live_preview_service()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .frames
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

#[tauri::command]
fn get_capture_preview_frame(id: String) -> tauri::ipc::Response {
    let frame = live_preview_service()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .frames
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(&id)
        .cloned()
        .unwrap_or_default();
    tauri::ipc::Response::new(frame)
}

fn run_live_preview_service(
    ids: Vec<String>,
    fps: u32,
    stop: Arc<AtomicBool>,
    frames: Arc<Mutex<std::collections::HashMap<String, Vec<u8>>>>,
) {
    let mut sessions = Vec::with_capacity(ids.len());
    let epoch = std::time::Instant::now();

    for id in ids {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Ok(target) = kelios_capture::resolve_capture_target(Some(&id)) else {
            continue;
        };
        let (sender, receiver) = crossbeam_channel::bounded(2);
        let config = kelios_capture::CaptureConfig {
            fps,
            target,
            capture_cursor: false,
            output_size: Some((LIVE_PREVIEW_WIDTH, LIVE_PREVIEW_HEIGHT)),
        };
        match kelios_capture::spawn_capture(
            &config,
            epoch,
            sender,
            receiver.clone(),
            stop.clone(),
        ) {
            Ok(handle) => sessions.push(LivePreviewSession {
                id,
                receiver,
                handle,
            }),
            Err(error) => eprintln!("could not start source preview: {error:#}"),
        }
        drain_live_preview_frames(&sessions, &frames);
    }

    while !stop.load(Ordering::Relaxed) {
        drain_live_preview_frames(&sessions, &frames);
        std::thread::sleep(std::time::Duration::from_millis(40));
    }

    for session in sessions {
        if let Err(error) = session.handle.stop() {
            eprintln!("could not stop source preview: {error:#}");
        }
    }
}

fn live_preview_fps(source_count: usize) -> u32 {
    match source_count {
        0..=4 => 6,
        5..=8 => 4,
        _ => 2,
    }
}

fn drain_live_preview_frames(
    sessions: &[LivePreviewSession],
    frames: &Mutex<std::collections::HashMap<String, Vec<u8>>>,
) {
    for session in sessions {
        let mut newest = None;
        while let Ok(frame) = session.receiver.try_recv() {
            newest = Some(frame);
        }
        let Some(frame) = newest.and_then(encode_live_preview_frame) else {
            continue;
        };
        frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(session.id.clone(), frame);
    }
}

fn encode_live_preview_frame(frame: kelios_capture::CapturedFrame) -> Option<Vec<u8>> {
    if frame.width == 0
        || frame.height == 0
        || frame.data.len()
            != frame.width as usize * frame.height as usize * 4
    {
        return None;
    }

    let scale = (LIVE_PREVIEW_WIDTH as f64 / frame.width as f64)
        .min(LIVE_PREVIEW_HEIGHT as f64 / frame.height as f64);
    let width = (frame.width as f64 * scale)
        .round()
        .clamp(1.0, LIVE_PREVIEW_WIDTH as f64) as u32;
    let height = (frame.height as f64 * scale)
        .round()
        .clamp(1.0, LIVE_PREVIEW_HEIGHT as f64) as u32;
    let offset_x = (LIVE_PREVIEW_WIDTH - width) / 2;
    let offset_y = (LIVE_PREVIEW_HEIGHT - height) / 2;
    let pixel_count = LIVE_PREVIEW_WIDTH as usize * LIVE_PREVIEW_HEIGHT as usize;
    let mut payload = Vec::with_capacity(8 + pixel_count * 4);
    payload.extend_from_slice(&LIVE_PREVIEW_WIDTH.to_le_bytes());
    payload.extend_from_slice(&LIVE_PREVIEW_HEIGHT.to_le_bytes());
    payload.resize(8 + pixel_count * 4, 0);
    let (pixels, remainder) = payload[8..].as_chunks_mut::<4>();
    debug_assert!(remainder.is_empty());
    for pixel in pixels {
        pixel[3] = 255;
    }

    for y in 0..height {
        let source_y = (u64::from(y) * u64::from(frame.height) / u64::from(height)) as usize;
        for x in 0..width {
            let source_x =
                (u64::from(x) * u64::from(frame.width) / u64::from(width)) as usize;
            let source = (source_y * frame.width as usize + source_x) * 4;
            let destination = 8
                + (((offset_y + y) * LIVE_PREVIEW_WIDTH + offset_x + x) as usize * 4);
            payload[destination] = frame.data[source + 2];
            payload[destination + 1] = frame.data[source + 1];
            payload[destination + 2] = frame.data[source];
            payload[destination + 3] = frame.data[source + 3];
        }
    }
    Some(payload)
}

fn stop_live_preview_runtime(runtime: Option<LivePreviewRuntime>) {
    let Some(runtime) = runtime else {
        return;
    };
    runtime.stop.store(true, Ordering::Relaxed);
    let _ = runtime.worker.join();
}

#[cfg(test)]
mod live_preview_tests {
    use super::*;

    #[test]
    fn preview_encoder_letterboxes_and_converts_bgra_to_rgba() {
        let encoded = encode_live_preview_frame(kelios_capture::CapturedFrame {
            data: vec![10, 20, 30, 255],
            width: 1,
            height: 1,
            timestamp_ms: 0,
        })
        .unwrap();
        assert_eq!(u32::from_le_bytes(encoded[0..4].try_into().unwrap()), 320);
        assert_eq!(u32::from_le_bytes(encoded[4..8].try_into().unwrap()), 180);
        let center = 8 + ((90 * 320 + 160) * 4);
        assert_eq!(&encoded[center..center + 4], &[30, 20, 10, 255]);
    }

    #[test]
    fn preview_rate_bounds_total_capture_pressure() {
        assert_eq!(live_preview_fps(1), 6);
        assert_eq!(live_preview_fps(7), 4);
        assert_eq!(live_preview_fps(20), 2);
    }
}
