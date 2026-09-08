//! kelios-capture — Windows Graphics Capture backend.
//!
//! M0 scope: primary monitor capture. The capture thread owns its own D3D11
//! device and polls the frame pool on that same thread (no cross-thread COM
//! marshalling), emitting contiguous BGRA frames paced to the target fps.
//! A 250 Hz thread samples the cursor into a shared slot for zoom-follow.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use crossbeam_channel::{Receiver, Sender, TrySendError};
use tracing::{debug, info};

use windows::{
    core::{factory, Interface},
    Graphics::{
        Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem},
        DirectX::Direct3D11::IDirect3DDevice,
        DirectX::DirectXPixelFormat,
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, POINT, RECT},
        System::WinRT::{
            CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE,
            DQTYPE_THREAD_CURRENT,
        },
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0},
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CPU_ACCESS_READ,
                D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
            Gdi::{
                GetMonitorInfoW, MonitorFromPoint, HMONITOR, MONITORINFO,
                MONITOR_DEFAULTTOPRIMARY, DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
            },
        },
        System::WinRT::{
            RoInitialize, RO_INIT_MULTITHREADED,
        },
        System::WinRT::Direct3D11::{
            CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
        },
        System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop,
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON},
            WindowsAndMessaging::{
                DispatchMessageW, GetCursorInfo, GetCursorPos, GetMessageW, LoadCursorW,
                TranslateMessage, CURSORINFO, CURSOR_SHOWING, HCURSOR, IDC_ARROW, IDC_HAND,
                IDC_IBEAM, MSG, WM_QUIT,
            },
        },
    },
};

/// Capture configuration.
#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// Target emitted fps (frames above this rate are drained but not copied).
    pub fps: u32,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self { fps: 30 }
    }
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
    pub updated_ms: u64,
    pub kind: CursorKind,
}

impl Default for CursorSample {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, updated_ms: 0, kind: CursorKind::default() }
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
    pub fn stop(mut self) {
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

/// Spawns cursor sampling (250 Hz) + monitor capture threads.
///
/// `epoch` is the shared engine clock: all timestamps are ms since it.
/// Blocks until capture is initialized (or fails) so WGC errors surface
/// to the caller instead of dying silently inside a thread.
pub fn spawn_monitor_capture(
    config: &CaptureConfig,
    epoch: Instant,
    frame_tx: Sender<CapturedFrame>,
    frame_rx: Receiver<CapturedFrame>,
    stop: Arc<AtomicBool>,
) -> Result<CaptureHandle> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let monitor_rect = monitor_rect(monitor)?;
    info!(
        "primary monitor: {}x{} at ({},{})",
        monitor_rect.2 - monitor_rect.0,
        monitor_rect.3 - monitor_rect.1,
        monitor_rect.0,
        monitor_rect.1
    );

    let cursor = Arc::new(Mutex::new(CursorSample::default()));
    let clicks: ClickQueue = Arc::new(Mutex::new(std::collections::VecDeque::new()));
    spawn_cursor_thread(epoch, monitor_rect, cursor.clone(), clicks.clone(), stop.clone());

    // One-shot channel: capture thread reports the source size + its thread
    // id (needed to post WM_QUIT on stop), or an initialization error.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(u32, u32, u32)>>();
    let config = config.clone();
    let stats = CaptureStats::default();
    let thread_stats = stats.clone();
    // HMONITOR is a raw handle (not Send) — pass its value and reconstruct.
    let monitor_value = monitor.0 as isize;
    let handle_stop = stop.clone();
    let join = thread::Builder::new()
        .name("kelios-capture".into())
        .spawn(move || {
            let monitor = HMONITOR(monitor_value as *mut std::ffi::c_void);
            if let Err(err) = run_capture(
                &config,
                epoch,
                monitor,
                monitor_rect,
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

    Ok(CaptureHandle { stats, cursor, clicks, source_size: (source_w_ready, source_h_ready), thread_id, stop: handle_stop, join: Some(join) })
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
    monitor_rect: (i32, i32, i32, i32),
    cursor: Arc<Mutex<CursorSample>>,
    clicks: ClickQueue,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("kelios-cursor".into())
        .spawn(move || {
            let period = Duration::from_millis(4); // 250 Hz
            let (ox, oy, _, _) = monitor_rect;
            let mut point = POINT::default();
            // Reference handles for the standard shapes: a process-local
            // custom cursor never equals these, and falls back to Arrow.
            let arrow = unsafe { LoadCursorW(None, IDC_ARROW) }.ok();
            let hand = unsafe { LoadCursorW(None, IDC_HAND) }.ok();
            let beam = unsafe { LoadCursorW(None, IDC_IBEAM) }.ok();
            // `updated_ms` means "when the mouse last MOVED": the sample is
            // only rewritten when the position actually changes, so idle
            // detection (auto zoom release) can rely on it. Shape changes
            // update `kind` alone and must not disturb the idle clock.
            let mut last_pos: Option<(i32, i32)> = None;
            let (mut prev_lb, mut prev_rb) = (false, false);
            while !stop.load(Ordering::Relaxed) {
                let kind = cursor_kind(arrow, hand, beam);
                // Rising-edge click detection for the ripple overlay.
                let lb = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } < 0;
                let rb = unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0;
                unsafe {
                    if GetCursorPos(&mut point).is_ok() {
                        let mut sample = cursor.lock().unwrap();
                        if last_pos != Some((point.x, point.y)) {
                            sample.x = (point.x - ox).max(0) as f32;
                            sample.y = (point.y - oy).max(0) as f32;
                            sample.updated_ms = epoch.elapsed().as_millis() as u64;
                            last_pos = Some((point.x, point.y));
                        }
                        if sample.kind != kind {
                            sample.kind = kind;
                        }
                        if (lb && !prev_lb) || (rb && !prev_rb) {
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
    monitor: HMONITOR,
    monitor_rect: (i32, i32, i32, i32),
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
    let item: GraphicsCaptureItem =
        unsafe { interop.CreateForMonitor(monitor) }.context("CreateForMonitor failed")?;
    let size: SizeInt32 = item.Size().context("failed to query capture item size")?;
    let source_w = size.Width.max(0) as u32;
    let source_h = size.Height.max(0) as u32;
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
        context,
        staging: Mutex::new(None),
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
    let _ = monitor_rect;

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
    context: ID3D11DeviceContext,
    staging: Mutex<Option<(ID3D11Texture2D, u32, u32)>>,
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
}

fn handle_frame_arrived(
    pool: &Direct3D11CaptureFramePool,
    handler: &FrameHandler,
) -> Result<()> {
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

    let width = content.Width as u32;
    let height = content.Height as u32;
    let data = copy_frame(
        &handler.state.0.device,
        &handler.state.0.context,
        &frame,
        width,
        height,
        &mut handler.state.0.staging.lock().unwrap(),
    )?;
    drop(frame);

    handler.stats.frames_captured.fetch_add(1, Ordering::Relaxed);
    let ts = handler.epoch.elapsed().as_millis() as u64;
    send_drop_oldest(
        &handler.tx,
        &handler.rx,
        CapturedFrame { data, width, height, timestamp_ms: ts },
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
    staging: &mut Option<(ID3D11Texture2D, u32, u32)>,
) -> Result<Vec<u8>> {
    let surface = frame.Surface().context("frame.Surface failed")?;
    let access: IDirect3DDxgiInterfaceAccess = surface.cast().context("cast to interface access")?;
    let texture: ID3D11Texture2D = unsafe { access.GetInterface() }
        .context("GetInterface (frame texture) failed")?;

    let reusable = matches!(staging, Some((_, w, h)) if *w == width && *h == height);
    if !reusable {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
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
        *staging = Some((tex.context("no staging texture")?, width, height));
        debug!("staging texture created for {width}x{height}");
    }
    let (staging_tex, _, _) = staging.as_ref().unwrap();

    let src_box = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: width,
        bottom: height,
        back: 1,
    };
    unsafe {
        context.CopySubresourceRegion(staging_tex, 0, 0, 0, 0, &texture, 0, Some(&src_box));
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { context.Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
        .context("Map (staging) failed")?;
    let row_pitch = mapped.RowPitch as usize;
    let mut data = Vec::with_capacity((width * height * 4) as usize);
    let src = mapped.pData as *const u8;
    for row in 0..height as usize {
        let start = row * row_pitch;
        let bytes = unsafe { std::slice::from_raw_parts(src.add(start), width as usize * 4) };
        data.extend_from_slice(bytes);
    }
    unsafe { context.Unmap(staging_tex, 0) };
    Ok(data)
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
        let direct_device: IDirect3DDevice =
            inspectable.cast().context("cast to IDirect3DDevice failed")?;
        Ok((device, direct_device))
    }
}
