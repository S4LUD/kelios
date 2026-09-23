use super::*;

pub fn spawn_capture(
    config: &CaptureConfig,
    epoch: Instant,
    frame_tx: Sender<CapturedFrame>,
    frame_rx: Receiver<CapturedFrame>,
    stop: Arc<AtomicBool>,
) -> Result<CaptureHandle> {
    // Do not invoke the request API for an app macOS already recognizes as
    // authorized. Besides being unnecessary, repeatedly requesting access
    // makes development builds appear to ask on every recording attempt.
    let screen_capture_allowed =
        unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() };
    if !screen_capture_allowed {
        bail!(
            "screen recording permission is required; enable Kelios in System Settings > Privacy & Security > Screen & System Audio Recording, then restart Kelios"
        );
    }
    let target = match &config.target {
        CaptureTarget::PrimaryDisplay => resolve_capture_target(None)?,
        other => other.clone(),
    };
    let first = capture_display(&target, epoch.elapsed().as_millis() as u64)?;
    let source_size = (first.width, first.height);
    let cursor_bounds = target.desktop_bounds();
    let stats = CaptureStats::default();
    let thread_stats = stats.clone();
    let thread_stop = stop.clone();
    let failure = Arc::new(Mutex::new(None));
    let thread_failure = failure.clone();
    let fps = config.fps.max(1);
    let join = thread::Builder::new()
        .name("kelios-capture-macos".into())
        .spawn(move || {
            let interval = Duration::from_secs_f64(1.0 / fps as f64);
            let mut next = Instant::now();
            send_drop_oldest(&frame_tx, &frame_rx, first, &thread_stats.frames_dropped);
            thread_stats.frames_captured.fetch_add(1, Ordering::Relaxed);
            while !thread_stop.load(Ordering::Relaxed) {
                next += interval;
                if let Some(wait) = next.checked_duration_since(Instant::now()) {
                    thread::sleep(wait);
                }
                match capture_display(&target, epoch.elapsed().as_millis() as u64) {
                    Ok(frame) => {
                        send_drop_oldest(&frame_tx, &frame_rx, frame, &thread_stats.frames_dropped);
                        thread_stats.frames_captured.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(err) => {
                        if !thread_stop.load(Ordering::Relaxed) {
                            *thread_failure
                                .lock()
                                .unwrap_or_else(|value| value.into_inner()) =
                                Some(format!("{err:#}"));
                        }
                        break;
                    }
                }
            }
        })
        .context("failed to spawn macOS capture thread")?;
    let cursor = Arc::new(Mutex::new(CursorSample::default()));
    let clicks = Arc::new(Mutex::new(VecDeque::new()));
    let keyboard_activity_ms = Arc::new(AtomicU64::new(0));
    let cursor_suppressed = Arc::new(AtomicBool::new(false));
    let drawing_cursor = Arc::new(AtomicBool::new(false));
    if config.capture_cursor {
        spawn_cursor_thread(
            epoch,
            cursor_bounds,
            source_size,
            cursor.clone(),
            clicks.clone(),
            cursor_suppressed.clone(),
            drawing_cursor.clone(),
            stop.clone(),
        );
    }
    Ok(CaptureHandle {
        stats,
        cursor,
        clicks,
        keyboard_activity_ms,
        source_size,
        cursor_suppressed,
        drawing_cursor,
        stop,
        failure,
        join: Some(join),
    })
}

pub fn capture_source_thumbnail(
    id: &str,
    max_width: u32,
    max_height: u32,
) -> Result<CapturedFrame> {
    let target = resolve_capture_target(Some(id))?;
    let frame = capture_display(&target, 0)?;
    let scale = (max_width as f64 / frame.width as f64)
        .min(max_height as f64 / frame.height as f64)
        .min(1.0);
    let width = (frame.width as f64 * scale).round().max(1.0) as u32;
    let height = (frame.height as f64 * scale).round().max(1.0) as u32;
    let mut data = vec![0; width as usize * height as usize * 4];
    for y in 0..height {
        for x in 0..width {
            let sx = (x as u64 * frame.width as u64 / width as u64) as usize;
            let sy = (y as u64 * frame.height as u64 / height as u64) as usize;
            let src = (sy * frame.width as usize + sx) * 4;
            let dst = (y as usize * width as usize + x as usize) * 4;
            data[dst..dst + 4].copy_from_slice(&frame.data[src..src + 4]);
        }
    }
    Ok(CapturedFrame {
        data,
        width,
        height,
        timestamp_ms: 0,
    })
}

pub fn primary_refresh_hz() -> Option<u32> {
    display_refresh_hz(unsafe { CGMainDisplayID() }).or(Some(60))
}

pub fn target_refresh_hz(target: &CaptureTarget) -> Option<u32> {
    let id = match target {
        CaptureTarget::PrimaryDisplay => unsafe { CGMainDisplayID() },
        CaptureTarget::Display { handle, .. }
        | CaptureTarget::Region {
            display_handle: handle,
            ..
        } => *handle as CGDirectDisplayID,
        CaptureTarget::Window { bounds, .. } => display_for_rect(*bounds)?,
    };
    display_refresh_hz(id).or(Some(60))
}

fn display_refresh_hz(id: CGDirectDisplayID) -> Option<u32> {
    let mode = unsafe { CGDisplayCopyDisplayMode(id) };
    if mode.is_null() {
        return None;
    }
    let refresh_rate = unsafe { CGDisplayModeGetRefreshRate(mode) };
    unsafe { CFRelease(mode) };
    rounded_refresh_hz(refresh_rate)
}

fn rounded_refresh_hz(refresh_rate: f64) -> Option<u32> {
    (refresh_rate.is_finite() && (1.0..=240.0).contains(&refresh_rate))
        .then(|| refresh_rate.round() as u32)
}

fn display_for_rect(rect: CaptureRect) -> Option<CGDirectDisplayID> {
    active_displays().into_iter().max_by_key(|id| {
        let display = display_bounds(*id);
        let left = i64::from(rect.x).max(i64::from(display.x));
        let top = i64::from(rect.y).max(i64::from(display.y));
        let right = (i64::from(rect.x) + i64::from(rect.width))
            .min(i64::from(display.x) + i64::from(display.width));
        let bottom = (i64::from(rect.y) + i64::from(rect.height))
            .min(i64::from(display.y) + i64::from(display.height));
        right.saturating_sub(left) as u64 * bottom.saturating_sub(top) as u64
    })
}
