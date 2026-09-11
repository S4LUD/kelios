//! Windows Graphics Capture backend.
//!
//! Captures a selected display, application window, or display-relative
//! custom area. The capture thread owns its D3D11 device and frame pool,
//! emitting contiguous BGRA frames paced to the target fps. A 250 Hz thread
//! samples the cursor into a shared slot for zoom-follow.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, TrySendError};
use tracing::{debug, info};

use windows::{
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem},
        DirectX::Direct3D11::IDirect3DDevice,
        DirectX::DirectXPixelFormat,
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND, LPARAM, POINT, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::{
                D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
                D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
                ID3D11Texture2D,
            },
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
            Gdi::{
                DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW,
                GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
                MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
            },
        },
        System::Threading::GetCurrentProcessId,
        System::WinRT::Direct3D11::{
            CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
        },
        System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        System::WinRT::{
            CreateDispatcherQueueController, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT,
            DispatcherQueueOptions,
        },
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, DispatchMessageW, EnumWindows, GA_ROOT, GetAncestor,
                GetCursorInfo, GetCursorPos, GetMessageW, GetWindowRect, GetWindowTextLengthW,
                GetWindowTextW, GetWindowThreadProcessId, HCURSOR, IDC_ARROW, IDC_HAND, IDC_IBEAM,
                IsIconic, IsWindowVisible, LoadCursorW, MONITORINFOF_PRIMARY, MSG,
                TranslateMessage, WM_QUIT, WindowFromPoint,
            },
        },
    },
    core::{BOOL, Interface, PCWSTR, factory},
};

/// Capture configuration.
#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// Target emitted fps (frames above this rate are drained but not copied).
    pub fps: u32,
    /// Validated native source selected immediately before recording.
    pub target: CaptureTarget,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            fps: 30,
            target: CaptureTarget::PrimaryDisplay,
        }
    }
}

/// Rectangle in physical desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// A native WGC source. Raw handles are short-lived identifiers and are
/// always revalidated immediately before a recording starts.
#[derive(Debug, Clone)]
pub enum CaptureTarget {
    PrimaryDisplay,
    Display {
        handle: isize,
        bounds: CaptureRect,
    },
    Window {
        handle: isize,
        bounds: CaptureRect,
    },
    Region {
        display_handle: isize,
        display_bounds: CaptureRect,
        region: CaptureRect,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSourceKind {
    Display,
    Window,
}

/// User-facing source returned by native enumeration.
#[derive(Debug, Clone)]
pub struct CaptureSource {
    pub id: String,
    pub name: String,
    pub kind: CaptureSourceKind,
    pub bounds: CaptureRect,
    pub primary: bool,
}

fn rect_from_win32(rect: RECT) -> Option<CaptureRect> {
    let width = (rect.right - rect.left).max(0) as u32;
    let height = (rect.bottom - rect.top).max(0) as u32;
    (width >= 16 && height >= 16).then_some(CaptureRect {
        x: rect.left,
        y: rect.top,
        width,
        height,
    })
}

unsafe extern "system" fn enum_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let sources = unsafe { &mut *(data.0 as *mut Vec<CaptureSource>) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        if let Some(bounds) = rect_from_win32(info.rcMonitor) {
            let primary = info.dwFlags & MONITORINFOF_PRIMARY != 0;
            sources.push(CaptureSource {
                id: format!("display:{}", monitor.0 as isize),
                name: String::new(),
                kind: CaptureSourceKind::Display,
                bounds,
                primary,
            });
        }
    }
    true.into()
}

unsafe extern "system" fn enum_window(hwnd: HWND, data: LPARAM) -> BOOL {
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
        return true.into();
    }
    let mut cloaked = 0u32;
    if unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked != 0
    {
        return true.into();
    }
    let title_len = unsafe { GetWindowTextLengthW(hwnd) };
    if title_len <= 0 {
        return true.into();
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == unsafe { GetCurrentProcessId() } {
        return true.into();
    }
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return true.into();
    }
    let Some(bounds) = rect_from_win32(rect) else {
        return true.into();
    };
    let mut title = vec![0u16; title_len as usize + 1];
    let copied = unsafe { GetWindowTextW(hwnd, &mut title) };
    if copied <= 0 {
        return true.into();
    }
    title.truncate(copied as usize);
    let name = String::from_utf16_lossy(&title).trim().to_owned();
    if name.is_empty() {
        return true.into();
    }
    let sources = unsafe { &mut *(data.0 as *mut Vec<CaptureSource>) };
    sources.push(CaptureSource {
        id: format!("window:{}", hwnd.0 as isize),
        name,
        kind: CaptureSourceKind::Window,
        bounds,
        primary: false,
    });
    true.into()
}

/// Enumerates viable displays and top-level application windows. Handles can
/// disappear at any time, so callers must pass the selected ID through
/// [`resolve_capture_target`] again when recording starts.
pub fn list_capture_sources() -> Vec<CaptureSource> {
    let mut sources: Vec<CaptureSource> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitor),
            LPARAM((&mut sources as *mut Vec<CaptureSource>) as isize),
        );
    }
    let mut display_number = 1usize;
    for source in sources.iter_mut() {
        if source.kind == CaptureSourceKind::Display {
            source.name = if source.primary {
                format!("Display {display_number} (Primary)")
            } else {
                format!("Display {display_number}")
            };
            display_number += 1;
        }
    }
    unsafe {
        let _ = EnumWindows(
            Some(enum_window),
            LPARAM((&mut sources as *mut Vec<CaptureSource>) as isize),
        );
    }
    sources
}

fn parse_handle(id: &str, prefix: &str) -> Option<isize> {
    id.strip_prefix(prefix)?.parse().ok()
}

/// Resolves and validates a source ID against a fresh native enumeration.
pub fn resolve_capture_target(id: Option<&str>) -> Result<CaptureTarget> {
    let sources = list_capture_sources();
    let source = match id.filter(|id| !id.is_empty()) {
        Some(id) => sources.iter().find(|source| source.id == id),
        None => sources
            .iter()
            .find(|source| source.kind == CaptureSourceKind::Display && source.primary),
    }
    .context("the selected capture target is no longer available")?;
    match source.kind {
        CaptureSourceKind::Display => Ok(CaptureTarget::Display {
            handle: parse_handle(&source.id, "display:").context("invalid display identifier")?,
            bounds: source.bounds,
        }),
        CaptureSourceKind::Window => Ok(CaptureTarget::Window {
            handle: parse_handle(&source.id, "window:").context("invalid window identifier")?,
            bounds: source.bounds,
        }),
    }
}

/// Creates a validated crop target inside a selected display. Coordinates are
/// relative to that display in physical pixels.
pub fn resolve_region_target(
    display_id: &str,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<CaptureTarget> {
    let display = resolve_capture_target(Some(display_id))?;
    let CaptureTarget::Display { handle, bounds } = display else {
        bail!("custom areas must belong to a display");
    };
    if width < 32 || height < 32 {
        bail!("capture area must be at least 32 by 32 pixels");
    }
    let right = x.checked_add(width).context("capture area is too wide")?;
    let bottom = y.checked_add(height).context("capture area is too tall")?;
    if right > bounds.width || bottom > bounds.height {
        bail!("capture area falls outside the selected display");
    }
    Ok(CaptureTarget::Region {
        display_handle: handle,
        display_bounds: bounds,
        region: CaptureRect {
            x: bounds.x + x as i32,
            y: bounds.y + y as i32,
            width,
            height,
        },
    })
}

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
}

impl Default for CursorSample {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            pixel_scale: 1.0,
            updated_ms: 0,
            kind: CursorKind::default(),
        }
    }
}

/// Refresh rate of the primary display in Hz ("the device fps"), or `None`
/// if it cannot be determined. Used to pace capture/encoding at what the
/// screen itself can show, so cursor motion in the recording is smooth.
pub fn primary_refresh_hz() -> Option<u32> {
    unsafe {
        let mut dm = DEVMODEW::default();
        dm.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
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
    /// Primary monitor size in px (the M0 source dimensions).
    pub source_size: (u32, u32),
    thread_id: u32,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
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
    let clicks: ClickQueue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    spawn_cursor_thread(
        epoch,
        target.clone(),
        cursor.clone(),
        clicks.clone(),
        stop.clone(),
    );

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
        source_size: (source_w_ready, source_h_ready),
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
        &CaptureConfig { fps: 15, target },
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
    let mut mode = DEVMODEW::default();
    mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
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

impl CaptureTarget {
    pub fn desktop_bounds(&self) -> CaptureRect {
        match self {
            Self::PrimaryDisplay => CaptureRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            Self::Display { bounds, .. }
            | Self::Window { bounds, .. }
            | Self::Region { region: bounds, .. } => *bounds,
        }
    }

    fn bounds(&self) -> CaptureRect {
        self.desktop_bounds()
    }
}

fn rect_from_tuple(rect: (i32, i32, i32, i32)) -> Result<CaptureRect> {
    rect_from_win32(RECT {
        left: rect.0,
        top: rect.1,
        right: rect.2,
        bottom: rect.3,
    })
    .context("capture target has no drawable area")
}

fn monitor_rect(monitor: HMONITOR) -> Result<(i32, i32, i32, i32)> {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info) };
    if ok.as_bool() {
        let r: RECT = info.rcMonitor;
        Ok((r.left, r.top, r.right, r.bottom))
    } else {
        bail!("GetMonitorInfoW failed for primary monitor")
    }
}

fn spawn_cursor_thread(
    epoch: Instant,
    target: CaptureTarget,
    cursor: Arc<Mutex<CursorSample>>,
    clicks: ClickQueue,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("kelios-cursor".into())
        .spawn(move || {
            let period = Duration::from_millis(4); // 250 Hz
            let mut point = POINT::default();
            // Reference handles for the standard shapes: a process-local
            // custom cursor never equals these, and falls back to Arrow.
            let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.ok();
            let hand = unsafe { LoadCursorW(None, IDC_HAND) }.ok();
            let beam = unsafe { LoadCursorW(None, IDC_IBEAM) }.ok();
            // `updated_ms` means "when the mouse last MOVED": the sample is
            // only rewritten when the position actually changes. Shape
            // changes update `kind` alone and preserve the movement clock.
            let mut last_pos: Option<(i32, i32)> = None;
            let (mut prev_lb, mut prev_rb) = (false, false);
            let own_process_id = unsafe { GetCurrentProcessId() };
            while !stop.load(Ordering::Relaxed) {
                let kind = cursor_kind(arrow, hand, beam);
                // Rising-edge click detection for the ripple overlay.
                let lb = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
                let rb = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
                unsafe {
                    if GetCursorPos(&mut point).is_ok() {
                        let bounds = match &target {
                            CaptureTarget::Window { handle, bounds } => {
                                let hwnd = HWND(*handle as *mut std::ffi::c_void);
                                let mut rect = RECT::default();
                                if GetWindowRect(hwnd, &mut rect).is_ok() {
                                    rect_from_win32(rect).unwrap_or(*bounds)
                                } else {
                                    *bounds
                                }
                            }
                            _ => target.bounds(),
                        };
                        let mut sample = cursor.lock().unwrap();
                        if last_pos != Some((point.x, point.y)) {
                            sample.x = (point.x - bounds.x).clamp(0, bounds.width as i32) as f32;
                            sample.y = (point.y - bounds.y).clamp(0, bounds.height as i32) as f32;
                            sample.updated_ms = epoch.elapsed().as_millis() as u64;
                            last_pos = Some((point.x, point.y));
                        }
                        if sample.kind != kind {
                            sample.kind = kind;
                        }
                        if ((lb && !prev_lb) || (rb && !prev_rb))
                            && !point_is_owned_by_process(point, own_process_id)
                        {
                            let (x, y) = (sample.x, sample.y);
                            drop(sample);
                            let mut q = clicks.lock().unwrap();
                            if q.len() >= 8 {
                                q.pop_front();
                            }
                            q.push_back(ClickEvent {
                                x,
                                y,
                                pressed_ms: epoch.elapsed().as_millis() as u64,
                                right: rb && !prev_rb,
                            });
                        }
                    }
                }
                prev_lb = lb;
                prev_rb = rb;
                thread::sleep(period);
            }
        })
        .expect("failed to spawn cursor thread");
}

/// Returns true when the pointer is over a top-level window owned by this
/// process. WebView child windows may run in a separate renderer process, so
/// resolve to the root native window before comparing process IDs.
fn point_is_owned_by_process(point: POINT, process_id: u32) -> bool {
    unsafe {
        let child = WindowFromPoint(point);
        if child.0.is_null() {
            return false;
        }
        let root = GetAncestor(child, GA_ROOT);
        let window = if root.0.is_null() { child } else { root };
        let mut owner_process_id = 0u32;
        let _ = GetWindowThreadProcessId(window, Some(&mut owner_process_id));
        owner_process_id == process_id
    }
}

/// Classifies the current system cursor by handle.
///
/// Hidden (OS suppresses it, e.g. while typing) maps to `Hidden` so the
/// overlay draws nothing; anything unrecognized maps to `Arrow`.
fn cursor_kind(arrow: Option<HCURSOR>, hand: Option<HCURSOR>, beam: Option<HCURSOR>) -> CursorKind {
    let mut info = CURSORINFO::default();
    info.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
    if unsafe { GetCursorInfo(&mut info) }.is_err() {
        return CursorKind::Arrow;
    }
    // CURSOR_SHOWING is the only documented flag: anything else means the
    // OS is hiding the cursor (e.g. while typing).
    if info.flags != CURSOR_SHOWING {
        return CursorKind::Hidden;
    }
    let current = Some(info.hCursor);
    if current == arrow {
        CursorKind::Arrow
    } else if current == hand {
        CursorKind::Hand
    } else if current == beam {
        CursorKind::IBeam
    } else {
        CursorKind::Arrow
    }
}

#[allow(clippy::too_many_arguments)]
fn run_capture(
    config: &CaptureConfig,
    epoch: Instant,
    target: CaptureTarget,
    frame_tx: Sender<CapturedFrame>,
    frame_rx: Receiver<CapturedFrame>,
    stop: Arc<AtomicBool>,
    stats: CaptureStats,
    ready_tx: std::sync::mpsc::Sender<Result<(u32, u32, u32)>>,
) -> Result<()> {
    // COM apartment for this thread (S_FALSE if already initialized).
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let (_d3d_device, direct_device) = create_capture_device()?;
    let interop: IGraphicsCaptureItemInterop =
        factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .context("failed to get IGraphicsCaptureItemInterop factory")?;
    let item: GraphicsCaptureItem = match &target {
        CaptureTarget::Display { handle, .. } => {
            unsafe { interop.CreateForMonitor(HMONITOR(*handle as *mut std::ffi::c_void)) }
                .context("CreateForMonitor failed")?
        }
        CaptureTarget::Window { handle, .. } => {
            unsafe { interop.CreateForWindow(HWND(*handle as *mut std::ffi::c_void)) }
                .context("CreateForWindow failed")?
        }
        CaptureTarget::Region { display_handle, .. } => {
            unsafe { interop.CreateForMonitor(HMONITOR(*display_handle as *mut std::ffi::c_void)) }
                .context("CreateForMonitor failed")?
        }
        CaptureTarget::PrimaryDisplay => unreachable!("primary target is resolved before capture"),
    };
    let size: SizeInt32 = item.Size().context("failed to query capture item size")?;
    let crop = match &target {
        CaptureTarget::Region {
            display_bounds,
            region,
            ..
        } => Some(CaptureCrop {
            x: (region.x - display_bounds.x).max(0) as u32,
            y: (region.y - display_bounds.y).max(0) as u32,
            width: region.width,
            height: region.height,
        }),
        _ => None,
    };
    let source_w = crop.map_or(size.Width.max(0) as u32, |crop| crop.width);
    let source_h = crop.map_or(size.Height.max(0) as u32, |crop| crop.height);
    debug!("WGC item size: {source_w}x{source_h}");

    // Events are delivered through a dispatcher queue on this thread —
    // the same proven recipe as the windows-capture crate.
    let dispatcher = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    }
    .context("CreateDispatcherQueueController failed")?;

    let frame_pool = Direct3D11CaptureFramePool::Create(
        &direct_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )
    .context("Create frame pool failed")?;
    let session = frame_pool
        .CreateCaptureSession(&item)
        .context("CreateCaptureSession failed")?;
    // Suppress the yellow capture border (Win11+; cosmetic if it fails).
    if let Err(err) = session.SetIsBorderRequired(false) {
        debug!("SetIsBorderRequired(false) unavailable: {err}");
    }
    // Hide the OS cursor from captured frames. The engine composites its
    // own vector cursor that scales crisply with the zoom — leaving the
    // baked cursor in shows a blurry double underneath the overlay.
    // Best-effort like the border flag above.
    if let Err(err) = session.SetIsCursorCaptureEnabled(false) {
        debug!("SetIsCursorCaptureEnabled(false) unavailable: {err}");
    }

    // D3D11 COM objects are not `Send`, but all frame work happens inside
    // WGC FrameArrived callbacks, which the OS serializes on one thread at a
    // time — so confining the state to the callback is sound.
    let context = unsafe { _d3d_device.GetImmediateContext() }.context("no immediate context")?;
    let callback_state = SendState(Arc::new(CallbackState {
        device: _d3d_device.clone(),
        direct_device: direct_device.clone(),
        context,
        staging: Mutex::new(None),
        pool_size: Mutex::new((size.Width.max(0) as u32, size.Height.max(0) as u32)),
    }));

    let interval = Duration::from_secs_f64(1.0 / config.fps.max(1) as f64);
    let last_emit = Arc::new(Mutex::new(Instant::now() - interval));
    let handler_state = FrameHandler {
        state: callback_state,
        tx: frame_tx,
        rx: frame_rx,
        stats: stats.clone(),
        last_emit,
        interval,
        epoch,
        crop,
        output_size: (source_w, source_h),
    };
    let event_handler = windows::Foundation::TypedEventHandler::<
        Direct3D11CaptureFramePool,
        windows::core::IInspectable,
    >::new(move |pool, _args| {
        if let Err(err) = handle_frame_arrived(pool.unwrap(), &handler_state) {
            tracing::warn!("frame handling failed: {err:#}");
        }
        Ok(())
    });
    frame_pool
        .FrameArrived(&event_handler)
        .context("FrameArrived registration failed")?;

    session.StartCapture().context("StartCapture failed")?;
    let thread_id = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    ready_tx.send(Ok((source_w, source_h, thread_id))).ok();
    // The dispatcher delivers FrameArrived on this thread; frame work (copy,
    // pacing, send) happens inside the handler. Pump messages until WM_QUIT
    // (posted by CaptureHandle::stop) or the stop flag.
    let mut msg = MSG::default();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
            -1 => bail!("GetMessageW failed in capture pump"),
            0 => break, // WM_QUIT
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    if let Ok(closable) = session.cast::<windows::Foundation::IClosable>() {
        let _ = closable.Close();
    }
    if let Ok(closable) = frame_pool.cast::<windows::Foundation::IClosable>() {
        let _ = closable.Close();
    }
    // Best-effort dispatcher shutdown; the controller is dropped with the
    // session teardown.
    let _ = dispatcher.ShutdownQueueAsync();
    info!(
        "capture stopped: {} frames captured, {} dropped",
        stats.captured(),
        stats.dropped()
    );
    Ok(())
}

/// D3D11 objects + staging texture used exclusively inside FrameArrived
/// callbacks. See `run_capture` for the Send-safety argument.
struct CallbackState {
    device: ID3D11Device,
    direct_device: IDirect3DDevice,
    context: ID3D11DeviceContext,
    staging: Mutex<Option<(ID3D11Texture2D, u32, u32)>>,
    pool_size: Mutex<(u32, u32)>,
}

#[allow(dead_code)]
struct SendState(Arc<CallbackState>);
unsafe impl Send for SendState {}
unsafe impl Sync for SendState {}

/// Everything the FrameArrived callback needs; captured by value.
struct FrameHandler {
    state: SendState,
    tx: Sender<CapturedFrame>,
    rx: Receiver<CapturedFrame>,
    stats: CaptureStats,
    last_emit: Arc<Mutex<Instant>>,
    interval: Duration,
    epoch: Instant,
    crop: Option<CaptureCrop>,
    output_size: (u32, u32),
}

#[derive(Debug, Clone, Copy)]
struct CaptureCrop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn handle_frame_arrived(pool: &Direct3D11CaptureFramePool, handler: &FrameHandler) -> Result<()> {
    // Always drain so the pool never lags behind realtime; only copy+emit
    // when the fps pacing window is open.
    let frame = match pool.TryGetNextFrame() {
        Ok(frame) => frame,
        Err(_) => return Ok(()), // no frame queued yet (change-driven delivery)
    };
    let content = match frame.ContentSize() {
        Ok(c) if c.Width > 0 && c.Height > 0 => c,
        _ => return Ok(()),
    };
    {
        let mut last = handler.last_emit.lock().unwrap();
        if last.elapsed() < handler.interval {
            return Ok(());
        }
        let now = Instant::now();
        // Advance from the prior deadline to avoid accumulating callback
        // scheduling jitter. Resync after a long stall instead of catching up.
        if now.duration_since(*last) > handler.interval * 3 {
            *last = now;
        } else {
            *last += handler.interval;
        }
    }

    let frame_width = content.Width as u32;
    let frame_height = content.Height as u32;
    let (mut data, mut width, mut height) = copy_frame(
        &handler.state.0.device,
        &handler.state.0.context,
        &frame,
        frame_width,
        frame_height,
        handler.crop,
        &mut handler.state.0.staging.lock().unwrap(),
    )?;
    drop(frame);

    let new_pool_size = (content.Width as u32, content.Height as u32);
    let mut pool_size = handler.state.0.pool_size.lock().unwrap();
    if *pool_size != new_pool_size {
        pool.Recreate(
            &handler.state.0.direct_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            content,
        )
        .context("could not resize the capture frame pool")?;
        *pool_size = new_pool_size;
    }
    drop(pool_size);

    if (width, height) != handler.output_size {
        data = scale_bgra_letterbox(
            &data,
            width,
            height,
            handler.output_size.0,
            handler.output_size.1,
        )?;
        (width, height) = handler.output_size;
    }

    handler
        .stats
        .frames_captured
        .fetch_add(1, Ordering::Relaxed);
    let ts = handler.epoch.elapsed().as_millis() as u64;
    send_drop_oldest(
        &handler.tx,
        &handler.rx,
        CapturedFrame {
            data,
            width,
            height,
            timestamp_ms: ts,
        },
        &handler.stats.frames_dropped,
    );
    Ok(())
}

/// Copies the frame's content region into a staging texture and reads it back
/// as contiguous BGRA bytes.
fn copy_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &Direct3D11CaptureFrame,
    width: u32,
    height: u32,
    crop: Option<CaptureCrop>,
    staging: &mut Option<(ID3D11Texture2D, u32, u32)>,
) -> Result<(Vec<u8>, u32, u32)> {
    let surface = frame.Surface().context("frame.Surface failed")?;
    let access: IDirect3DDxgiInterfaceAccess =
        surface.cast().context("cast to interface access")?;
    let texture: ID3D11Texture2D =
        unsafe { access.GetInterface() }.context("GetInterface (frame texture) failed")?;
    let mut texture_desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { texture.GetDesc(&mut texture_desc) };
    let width = width.min(texture_desc.Width);
    let height = height.min(texture_desc.Height);

    let (left, top, output_width, output_height) = match crop {
        Some(crop) => {
            let left = crop.x.min(width.saturating_sub(1));
            let top = crop.y.min(height.saturating_sub(1));
            let output_width = crop.width.min(width.saturating_sub(left));
            let output_height = crop.height.min(height.saturating_sub(top));
            if output_width == 0 || output_height == 0 {
                bail!("selected capture area is outside the current display frame");
            }
            (left, top, output_width, output_height)
        }
        None => (0, 0, width, height),
    };
    let reusable = matches!(staging, Some((_, w, h)) if *w == output_width && *h == output_height);
    if !reusable {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: output_width,
            Height: output_height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: (D3D11_CPU_ACCESS_READ.0) as u32,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .context("CreateTexture2D (staging) failed")?;
        }
        *staging = Some((
            tex.context("no staging texture")?,
            output_width,
            output_height,
        ));
        debug!("staging texture created for {output_width}x{output_height}");
    }
    let (staging_tex, _, _) = staging.as_ref().unwrap();

    let src_box = D3D11_BOX {
        left,
        top,
        front: 0,
        right: left + output_width,
        bottom: top + output_height,
        back: 1,
    };
    unsafe {
        context.CopySubresourceRegion(staging_tex, 0, 0, 0, 0, &texture, 0, Some(&src_box));
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { context.Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
        .context("Map (staging) failed")?;
    let row_pitch = mapped.RowPitch as usize;
    let mut data = Vec::with_capacity((output_width * output_height * 4) as usize);
    let src = mapped.pData as *const u8;
    for row in 0..output_height as usize {
        let start = row * row_pitch;
        let bytes =
            unsafe { std::slice::from_raw_parts(src.add(start), output_width as usize * 4) };
        data.extend_from_slice(bytes);
    }
    unsafe { context.Unmap(staging_tex, 0) };
    Ok((data, output_width, output_height))
}

/// Bilinear aspect-fit into a stable black canvas. WGC window dimensions can
/// change while recording; encoders require every raw frame to remain the
/// exact dimensions announced at startup.
fn scale_bgra_letterbox(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    output_width: u32,
    output_height: u32,
) -> Result<Vec<u8>> {
    let expected = source_width as usize * source_height as usize * 4;
    if source_width == 0
        || source_height == 0
        || output_width == 0
        || output_height == 0
        || source.len() != expected
    {
        bail!("invalid frame dimensions during target resize");
    }
    let scale = (output_width as f64 / source_width as f64)
        .min(output_height as f64 / source_height as f64);
    let scaled_width = ((source_width as f64 * scale).round() as u32).clamp(1, output_width);
    let scaled_height = ((source_height as f64 * scale).round() as u32).clamp(1, output_height);
    let offset_x = (output_width - scaled_width) / 2;
    let offset_y = (output_height - scaled_height) / 2;
    let mut output = vec![0u8; output_width as usize * output_height as usize * 4];
    for y in 0..scaled_height {
        let gy = ((y as f32 + 0.5) * source_height as f32 / scaled_height as f32 - 0.5)
            .clamp(0.0, source_height as f32 - 1.0);
        let y0 = gy.floor() as u32;
        let y1 = (y0 + 1).min(source_height - 1);
        let fy = gy.fract();
        for x in 0..scaled_width {
            let gx = ((x as f32 + 0.5) * source_width as f32 / scaled_width as f32 - 0.5)
                .clamp(0.0, source_width as f32 - 1.0);
            let x0 = gx.floor() as u32;
            let x1 = (x0 + 1).min(source_width - 1);
            let fx = gx.fract();
            let destination = (((y + offset_y) * output_width + x + offset_x) * 4) as usize;
            for channel in 0..4usize {
                let sample = |sx: u32, sy: u32| {
                    source[((sy * source_width + sx) * 4) as usize + channel] as f32
                };
                let a = sample(x0, y0);
                let b = sample(x1, y0);
                let c = sample(x0, y1);
                let d = sample(x1, y1);
                output[destination + channel] =
                    (a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy)
                        .round()
                        .clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(output)
}

fn create_capture_device() -> Result<(ID3D11Device, IDirect3DDevice)> {
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .context("D3D11CreateDevice failed")?;
        let device = device.context("D3D11CreateDevice returned no device")?;
        let dxgi_device: IDXGIDevice = device.cast().context("cast to IDXGIDevice failed")?;
        let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
            .context("CreateDirect3D11DeviceFromDXGIDevice failed")?;
        let direct_device: IDirect3DDevice = inspectable
            .cast()
            .context("cast to IDirect3DDevice failed")?;
        Ok((device, direct_device))
    }
}
