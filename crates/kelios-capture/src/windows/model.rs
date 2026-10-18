use super::*;

/// One captured frame: contiguous top-down BGRA, `width * height * 4` bytes.
#[derive(Debug)]
pub struct CapturedFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Milliseconds since the engine epoch.
    pub timestamp_ms: u64,
}

/// Shape of the system cursor, mirrored by the engine's crisp overlay so the
/// recording shows an arrow, hand, or I-beam exactly when the desktop does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorKind {
    /// Normal pointer (and fallback for unrecognized custom cursors).
    #[default]
    Arrow,
    /// Link / clickable hover.
    Hand,
    /// Pointer moving while a mouse button remains held.
    Grabbing,
    /// Presenter drawing with the Kelios annotation tools.
    Pencil,
    /// Text field / typing.
    IBeam,
    /// Cursor hidden by the OS (e.g. while typing) — draw nothing.
    Hidden,
}

/// A mouse press sampled by the cursor thread, in source pixels.
#[derive(Debug, Clone, Copy)]
pub struct ClickEvent {
    pub x: f32,
    pub y: f32,
    /// ms since the engine epoch (same clock as `CursorSample::updated_ms`).
    pub pressed_ms: u64,
    /// Right button (vs left).
    pub right: bool,
}

/// Bounded queue of recent clicks feeding the ripple overlay.
/// Oldest entries are evicted past capacity — the transform drains it.
pub type ClickQueue = Arc<Mutex<std::collections::VecDeque<ClickEvent>>>;

/// Latest cursor position, monitor-relative, in source pixels.
#[derive(Debug, Clone, Copy)]
pub struct CursorSample {
    pub x: f32,
    pub y: f32,
    /// Windows retains the established cursor overlay size at 1×.
    pub pixel_scale: f32,
    pub updated_ms: u64,
    pub kind: CursorKind,
    pub primary_down: bool,
    /// Native caret center in capture-relative pixels, when exposed by the
    /// foreground app during typing. Never contains text or key identities.
    pub typing_focus: Option<(f32, f32)>,
}

impl Default for CursorSample {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            pixel_scale: 1.0,
            updated_ms: 0,
            kind: CursorKind::default(),
            primary_down: false,
            typing_focus: None,
        }
    }
}

/// Refresh rate of the primary display in Hz ("the device fps"), or `None`
/// if it cannot be determined. Used to pace capture/encoding at what the
/// screen itself can show, so cursor motion in the recording is smooth.
pub fn primary_refresh_hz() -> Option<u32> {
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if EnumDisplaySettingsW(None, ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
            let hz = dm.dmDisplayFrequency;
            if hz > 0 {
                return Some(hz);
            }
        }
    }
    None
}

/// Shared capture counters for pipeline stats.
#[derive(Clone, Default)]
pub struct CaptureStats {
    pub frames_captured: Arc<AtomicU64>,
    pub frames_dropped: Arc<AtomicU64>,
}

impl CaptureStats {
    pub fn captured(&self) -> u64 {
        self.frames_captured.load(Ordering::Relaxed)
    }
    pub fn dropped(&self) -> u64 {
        self.frames_dropped.load(Ordering::Relaxed)
    }
}

/// Handle to a running capture session.
pub struct CaptureHandle {
    pub stats: CaptureStats,
    /// Latest cursor sample (monitor-relative px).
    pub cursor: Arc<Mutex<CursorSample>>,
    /// Recent mouse presses for the click-ripple overlay.
    pub clicks: ClickQueue,
    /// Latest keyboard activity timestamp. Key identities are never retained.
    pub keyboard_activity_ms: Arc<AtomicU64>,
    /// Primary monitor size in px (the M0 source dimensions).
    pub source_size: (u32, u32),
    cursor_suppressed: Arc<AtomicBool>,
    drawing_cursor: Arc<AtomicBool>,
    thread_id: u32,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn set_cursor_suppressed(&self, suppressed: bool) {
        self.cursor_suppressed.store(suppressed, Ordering::Release);
    }

    pub fn set_drawing_cursor(&self, active: bool) {
        self.drawing_cursor.store(active, Ordering::Release);
    }

    /// Stops capture (posts WM_QUIT to unblock the message pump) and joins
    /// the threads.
    pub fn stop(mut self) -> Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                self.thread_id,
                WM_QUIT,
                Default::default(),
                Default::default(),
            );
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        Ok(())
    }
}

/// Sends `value`, dropping the oldest queued frame when the channel is full
/// (bounded queues must never grow — plan §3.2 rule 3).
pub fn send_drop_oldest<T>(tx: &Sender<T>, rx: &Receiver<T>, value: T, dropped: &AtomicU64) {
    let mut value = value;
    loop {
        match tx.try_send(value) {
            Ok(()) => return,
            Err(TrySendError::Full(v)) => {
                // Take the frame back, evict one, and retry.
                value = v;
                match rx.try_recv() {
                    Ok(_) => {
                        dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    // Channel emptying or disconnected — drop this frame.
                    Err(_) => return,
                }
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
    }
}

/// Spawns cursor sampling (250 Hz) plus native target capture.
///
/// `epoch` is the shared engine clock: all timestamps are ms since it.
/// Blocks until capture is initialized (or fails) so WGC errors surface
/// to the caller instead of dying silently inside a thread.
pub fn spawn_capture(
    config: &CaptureConfig,
    epoch: Instant,
    frame_tx: Sender<CapturedFrame>,
    frame_rx: Receiver<CapturedFrame>,
    stop: Arc<AtomicBool>,
) -> Result<CaptureHandle> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let target = match &config.target {
        CaptureTarget::PrimaryDisplay => {
            let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
            let bounds = rect_from_tuple(monitor_rect(monitor)?)?;
            CaptureTarget::Display {
                handle: monitor.0 as isize,
                bounds,
            }
        }
        target => target.clone(),
    };
    let target_bounds = target.bounds();
    info!(
        "capture target: {}x{} at ({},{})",
        target_bounds.width, target_bounds.height, target_bounds.x, target_bounds.y
    );

    let cursor = Arc::new(Mutex::new(CursorSample::default()));
    let cursor_suppressed = Arc::new(AtomicBool::new(false));
    let drawing_cursor = Arc::new(AtomicBool::new(false));
    let clicks: ClickQueue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let keyboard_activity_ms = Arc::new(AtomicU64::new(0));
    if config.capture_cursor {
        spawn_cursor_thread(
            epoch,
            target.clone(),
            cursor.clone(),
            clicks.clone(),
            keyboard_activity_ms.clone(),
            cursor_suppressed.clone(),
            drawing_cursor.clone(),
            stop.clone(),
        );
    }

    // One-shot channel: capture thread reports the source size + its thread
    // id (needed to post WM_QUIT on stop), or an initialization error.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(u32, u32, u32)>>();
    let config = config.clone();
    let stats = CaptureStats::default();
    let thread_stats = stats.clone();
    let handle_stop = stop.clone();
    let join = thread::Builder::new()
        .name("kelios-capture".into())
        .spawn(move || {
            if let Err(err) = run_capture(
                &config,
                epoch,
                target,
                frame_tx,
                frame_rx,
                stop,
                thread_stats,
                ready_tx.clone(),
            ) {
                let _ = ready_tx.send(Err(err));
            }
        })
        .context("failed to spawn capture thread")?;

    let ready = ready_rx
        .recv_timeout(Duration::from_secs(10))
        .context("capture thread did not initialize within 10s")?
        .context("capture initialization failed")?;
    let (source_w_ready, source_h_ready, thread_id) = ready;

    Ok(CaptureHandle {
        stats,
        cursor,
        clicks,
        keyboard_activity_ms,
        source_size: (source_w_ready, source_h_ready),
        cursor_suppressed,
        drawing_cursor,
        thread_id,
        stop: handle_stop,
        join: Some(join),
    })
}

/// Captures one native frame and scales it into a small, stable preview.
/// Source pickers use this instead of attempting to screen-capture from the
/// webview, which would fail for occluded windows and protected app UI.
pub fn capture_source_thumbnail(id: &str, width: u32, height: u32) -> Result<CapturedFrame> {
    if width == 0 || height == 0 || width > 640 || height > 360 {
        bail!("invalid capture preview dimensions");
    }
    let target = resolve_capture_target(Some(id))?;
    let (tx, rx) = crossbeam_channel::bounded(2);
    let stop = Arc::new(AtomicBool::new(false));
    let epoch = Instant::now();
    let handle = spawn_capture(
        &CaptureConfig {
            fps: 15,
            target,
            capture_cursor: false,
            output_size: Some((width, height)),
        },
        epoch,
        tx,
        rx.clone(),
        stop,
    )?;
    let result = rx
        .recv_timeout(Duration::from_secs(2))
        .context("capture target did not produce a preview frame");
    let _ = handle.stop();
    let frame = result?;
    let data = scale_bgra_letterbox(&frame.data, frame.width, frame.height, width, height)?;
    Ok(CapturedFrame {
        data,
        width,
        height,
        timestamp_ms: frame.timestamp_ms,
    })
}

/// Refresh rate of the monitor hosting the selected target. Window targets
/// use the monitor nearest the window center; regions retain their display.
pub fn target_refresh_hz(target: &CaptureTarget) -> Option<u32> {
    let monitor = match target {
        CaptureTarget::Display { handle, .. } => HMONITOR(*handle as *mut std::ffi::c_void),
        CaptureTarget::Region { display_handle, .. } => {
            HMONITOR(*display_handle as *mut std::ffi::c_void)
        }
        CaptureTarget::Window { bounds, .. } => unsafe {
            MonitorFromPoint(
                POINT {
                    x: bounds.x + bounds.width as i32 / 2,
                    y: bounds.y + bounds.height as i32 / 2,
                },
                MONITOR_DEFAULTTONEAREST,
            )
        },
        CaptureTarget::PrimaryDisplay => unsafe {
            MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)
        },
    };
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool() {
        return None;
    }
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    if unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
    }
    .as_bool()
        && mode.dmDisplayFrequency > 0
    {
        Some(mode.dmDisplayFrequency)
    } else {
        None
    }
}
