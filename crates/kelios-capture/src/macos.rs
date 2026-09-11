//! macOS display/region capture through CoreGraphics and application-window
//! capture through the native macOS backend in `xcap`.

use std::{
    collections::VecDeque,
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, TrySendError};

type CGDirectDisplayID = u32;
type CGError = i32;
type CGImageRef = *const c_void;
type CGDisplayModeRef = *const c_void;
type CGDataProviderRef = *const c_void;
type CGEventRef = *const c_void;
type CFDataRef = *const c_void;
type CFTypeRef = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(
        max_displays: u32,
        displays: *mut CGDirectDisplayID,
        count: *mut u32,
    ) -> CGError;
    fn CGMainDisplayID() -> CGDirectDisplayID;
    fn CGDisplayBounds(display: CGDirectDisplayID) -> CGRect;
    fn CGDisplayCreateImage(display: CGDirectDisplayID) -> CGImageRef;
    fn CGDisplayCopyDisplayMode(display: CGDirectDisplayID) -> CGDisplayModeRef;
    fn CGDisplayModeGetRefreshRate(mode: CGDisplayModeRef) -> f64;
    fn CGImageGetWidth(image: CGImageRef) -> usize;
    fn CGImageGetHeight(image: CGImageRef) -> usize;
    fn CGImageGetBytesPerRow(image: CGImageRef) -> usize;
    fn CGImageGetDataProvider(image: CGImageRef) -> CGDataProviderRef;
    fn CGDataProviderCopyData(provider: CGDataProviderRef) -> CFDataRef;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    fn CGEventCreate(source: *const c_void) -> CGEventRef;
    fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    fn CGEventSourceButtonState(state_id: i32, button: u32) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: CFDataRef) -> *const u8;
    fn CFDataGetLength(data: CFDataRef) -> isize;
    fn CFRelease(value: CFTypeRef);
}

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    pub fps: u32,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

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

impl CaptureTarget {
    pub fn desktop_bounds(&self) -> CaptureRect {
        match self {
            Self::PrimaryDisplay => display_bounds(unsafe { CGMainDisplayID() }),
            Self::Display { bounds, .. }
            | Self::Window { bounds, .. }
            | Self::Region { region: bounds, .. } => *bounds,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSourceKind {
    Display,
    Window,
}

#[derive(Debug, Clone)]
pub struct CaptureSource {
    pub id: String,
    pub name: String,
    pub kind: CaptureSourceKind,
    pub bounds: CaptureRect,
    pub primary: bool,
}

fn display_bounds(id: CGDirectDisplayID) -> CaptureRect {
    let rect = unsafe { CGDisplayBounds(id) };
    CaptureRect {
        x: rect.origin.x.round() as i32,
        y: rect.origin.y.round() as i32,
        width: rect.size.width.round().max(0.0) as u32,
        height: rect.size.height.round().max(0.0) as u32,
    }
}

fn active_displays() -> Vec<CGDirectDisplayID> {
    let mut count = 0;
    if unsafe { CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) } != 0 || count == 0 {
        return Vec::new();
    }
    let mut displays = vec![0; count as usize];
    if unsafe { CGGetActiveDisplayList(count, displays.as_mut_ptr(), &mut count) } != 0 {
        return Vec::new();
    }
    displays.truncate(count as usize);
    displays
}

pub fn list_capture_sources() -> Vec<CaptureSource> {
    let primary = unsafe { CGMainDisplayID() };
    let mut sources = active_displays()
        .into_iter()
        .enumerate()
        .map(|(index, id)| CaptureSource {
            id: format!("display:{id}"),
            name: if id == primary {
                format!("Display {} (Primary)", index + 1)
            } else {
                format!("Display {}", index + 1)
            },
            kind: CaptureSourceKind::Display,
            bounds: display_bounds(id),
            primary: id == primary,
        })
        .collect::<Vec<_>>();
    let own_pid = std::process::id();
    if let Ok(windows) = xcap::Window::all() {
        sources.extend(windows.into_iter().filter_map(|window| {
            let id = window.id().ok()?;
            let pid = window.pid().ok()?;
            let title = window.title().ok()?;
            let app = window.app_name().ok()?;
            let width = window.width().ok()?;
            let height = window.height().ok()?;
            if pid == own_pid
                || title.trim().is_empty()
                || width < 64
                || height < 64
                || window.is_minimized().unwrap_or(false)
            {
                return None;
            }
            Some(CaptureSource {
                id: format!("window:{id}"),
                name: if app.trim().is_empty() {
                    title
                } else {
                    format!("{app} — {title}")
                },
                kind: CaptureSourceKind::Window,
                bounds: CaptureRect {
                    x: window.x().unwrap_or(0),
                    y: window.y().unwrap_or(0),
                    width,
                    height,
                },
                primary: false,
            })
        }));
    }
    sources
}

pub fn resolve_capture_target(id: Option<&str>) -> Result<CaptureTarget> {
    let sources = list_capture_sources();
    let source = id
        .filter(|value| !value.is_empty())
        .and_then(|id| sources.iter().find(|source| source.id == id))
        .or_else(|| sources.iter().find(|source| source.primary))
        .context("the selected capture target is no longer available")?;
    let handle = source
        .id
        .split_once(':')
        .context("invalid capture identifier")?
        .1
        .parse::<u32>()? as isize;
    match source.kind {
        CaptureSourceKind::Display => Ok(CaptureTarget::Display {
            handle,
            bounds: source.bounds,
        }),
        CaptureSourceKind::Window => Ok(CaptureTarget::Window {
            handle,
            bounds: source.bounds,
        }),
    }
}

pub fn resolve_region_target(
    display_id: &str,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
) -> Result<CaptureTarget> {
    let CaptureTarget::Display { handle, bounds } = resolve_capture_target(Some(display_id))?
    else {
        bail!("custom areas must belong to a display");
    };
    if width < 32
        || height < 32
        || x.saturating_add(width) > bounds.width
        || y.saturating_add(height) > bounds.height
    {
        bail!("capture area is invalid or falls outside the selected display");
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

#[derive(Debug)]
pub struct CapturedFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorKind {
    #[default]
    Arrow,
    Hand,
    IBeam,
    Hidden,
}

#[derive(Debug, Clone, Copy)]
pub struct ClickEvent {
    pub x: f32,
    pub y: f32,
    pub pressed_ms: u64,
    pub right: bool,
}
pub type ClickQueue = Arc<Mutex<VecDeque<ClickEvent>>>;

#[derive(Debug, Clone, Copy)]
pub struct CursorSample {
    pub x: f32,
    pub y: f32,
    /// Physical pixels per desktop point for cursor overlay sizing.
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
            kind: CursorKind::Hidden,
        }
    }
}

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

pub struct CaptureHandle {
    pub stats: CaptureStats,
    pub cursor: Arc<Mutex<CursorSample>>,
    pub clicks: ClickQueue,
    pub source_size: (u32, u32),
    stop: Arc<AtomicBool>,
    failure: Arc<Mutex<Option<String>>>,
    join: Option<JoinHandle<()>>,
}

impl CaptureHandle {
    pub fn stop(mut self) -> Result<()> {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        if let Some(failure) = self
            .failure
            .lock()
            .unwrap_or_else(|value| value.into_inner())
            .take()
        {
            bail!("macOS screen capture stopped: {failure}");
        }
        Ok(())
    }
}

pub fn send_drop_oldest<T>(tx: &Sender<T>, rx: &Receiver<T>, value: T, dropped: &AtomicU64) {
    let mut value = value;
    loop {
        match tx.try_send(value) {
            Ok(()) => return,
            Err(TrySendError::Full(returned)) => {
                value = returned;
                if rx.try_recv().is_ok() {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(TrySendError::Disconnected(_)) => return,
        }
    }
}

fn display_id(target: &CaptureTarget) -> Result<CGDirectDisplayID> {
    match target {
        CaptureTarget::PrimaryDisplay => Ok(unsafe { CGMainDisplayID() }),
        CaptureTarget::Display { handle, .. }
        | CaptureTarget::Region {
            display_handle: handle,
            ..
        } => Ok(*handle as u32),
        CaptureTarget::Window { .. } => {
            bail!("window capture requires the upcoming ScreenCaptureKit backend")
        }
    }
}

/// Converts CoreGraphics desktop coordinates (points on Retina displays) to
/// offsets in the physical-pixel image returned by `CGDisplayCreateImage`.
fn display_pixel_crop(
    target: &CaptureTarget,
    display: CaptureRect,
    image_width: usize,
    image_height: usize,
) -> Result<(usize, usize, usize, usize)> {
    if display.width == 0 || display.height == 0 || image_width == 0 || image_height == 0 {
        bail!("CoreGraphics returned invalid display dimensions");
    }
    let CaptureTarget::Region { region, .. } = target else {
        return Ok((0, 0, image_width, image_height));
    };

    let scale_x = image_width as f64 / display.width as f64;
    let scale_y = image_height as f64 / display.height as f64;
    let logical_x = (region.x - display.x).max(0) as f64;
    let logical_y = (region.y - display.y).max(0) as f64;
    let left = (logical_x * scale_x).round() as usize;
    let top = (logical_y * scale_y).round() as usize;
    let right = ((logical_x + region.width as f64) * scale_x).round() as usize;
    let bottom = ((logical_y + region.height as f64) * scale_y).round() as usize;
    let left = left.min(image_width);
    let top = top.min(image_height);
    let right = right.clamp(left, image_width);
    let bottom = bottom.clamp(top, image_height);
    if right == left || bottom == top {
        bail!("selected capture area is outside the current display frame");
    }
    Ok((left, top, right - left, bottom - top))
}

fn capture_display(target: &CaptureTarget, timestamp_ms: u64) -> Result<CapturedFrame> {
    if let CaptureTarget::Window { handle, .. } = target {
        return capture_window(*handle as u32, timestamp_ms);
    }
    let id = display_id(target)?;
    let image = unsafe { CGDisplayCreateImage(id) };
    if image.is_null() {
        bail!("macOS denied screen capture; enable Screen Recording for Kelios in System Settings");
    }
    let width = unsafe { CGImageGetWidth(image) };
    let height = unsafe { CGImageGetHeight(image) };
    let display = display_bounds(id);
    let (offset_x, offset_y, out_width, out_height) =
        match display_pixel_crop(target, display, width, height) {
            Ok(crop) => crop,
            Err(err) => {
                unsafe { CFRelease(image) };
                return Err(err);
            }
        };
    let stride = unsafe { CGImageGetBytesPerRow(image) };
    let provider = unsafe { CGImageGetDataProvider(image) };
    let data = if provider.is_null() {
        std::ptr::null()
    } else {
        unsafe { CGDataProviderCopyData(provider) }
    };
    if data.is_null() {
        unsafe { CFRelease(image) };
        bail!("CoreGraphics returned no display pixels");
    }
    let ptr = unsafe { CFDataGetBytePtr(data) };
    let len = unsafe { CFDataGetLength(data) }.max(0) as usize;
    let source = unsafe { std::slice::from_raw_parts(ptr, len) };
    let mut pixels = Vec::with_capacity(out_width * out_height * 4);
    for y in 0..out_height {
        let start = (offset_y + y) * stride + offset_x * 4;
        let end = start.saturating_add(out_width * 4).min(source.len());
        if end - start != out_width * 4 {
            break;
        }
        pixels.extend_from_slice(&source[start..end]);
    }
    unsafe {
        CFRelease(data);
        CFRelease(image);
    }
    if pixels.len() != out_width * out_height * 4 {
        bail!("CoreGraphics returned an incomplete display frame");
    }
    Ok(CapturedFrame {
        data: pixels,
        width: out_width as u32,
        height: out_height as u32,
        timestamp_ms,
    })
}

fn capture_window(window_id: u32, timestamp_ms: u64) -> Result<CapturedFrame> {
    let window = xcap::Window::all()
        .context("could not enumerate macOS windows")?
        .into_iter()
        .find(|window| window.id().ok() == Some(window_id))
        .context("the selected window is no longer available")?;
    let image = window
        .capture_image()
        .context("could not capture the selected window")?;
    let (width, height) = image.dimensions();
    let mut data = image.into_raw();
    // The recording pipeline consumes BGRA while `image` exposes RGBA.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(CapturedFrame {
        data,
        width,
        height,
        timestamp_ms,
    })
}

fn spawn_cursor_thread(
    epoch: Instant,
    bounds: CaptureRect,
    source_size: (u32, u32),
    cursor: Arc<Mutex<CursorSample>>,
    clicks: ClickQueue,
    stop: Arc<AtomicBool>,
) {
    let _ = thread::Builder::new()
        .name("kelios-cursor-macos".into())
        .spawn(move || {
            let mut previous = [false; 2];
            let scale_x = source_size.0 as f64 / bounds.width.max(1) as f64;
            let scale_y = source_size.1 as f64 / bounds.height.max(1) as f64;
            let cursor_pixel_scale = ((scale_x + scale_y) * 0.5) as f32;
            while !stop.load(Ordering::Relaxed) {
                let event = unsafe { CGEventCreate(std::ptr::null()) };
                if !event.is_null() {
                    let point = unsafe { CGEventGetLocation(event) };
                    unsafe {
                        CFRelease(event);
                    }
                    let logical_x = point.x - bounds.x as f64;
                    let logical_y = point.y - bounds.y as f64;
                    let inside = logical_x >= 0.0
                        && logical_y >= 0.0
                        && logical_x < bounds.width as f64
                        && logical_y < bounds.height as f64;
                    let x = (logical_x * scale_x) as f32;
                    let y = (logical_y * scale_y) as f32;
                    let timestamp = epoch.elapsed().as_millis() as u64;
                    *cursor.lock().unwrap_or_else(|value| value.into_inner()) = CursorSample {
                        x,
                        y,
                        pixel_scale: cursor_pixel_scale,
                        updated_ms: timestamp,
                        kind: if inside {
                            CursorKind::Arrow
                        } else {
                            CursorKind::Hidden
                        },
                    };
                    for (button, right) in [(0u32, false), (1u32, true)] {
                        let down = unsafe { CGEventSourceButtonState(1, button) };
                        if down && !previous[button as usize] && inside {
                            let mut queue =
                                clicks.lock().unwrap_or_else(|value| value.into_inner());
                            if queue.len() >= 16 {
                                queue.pop_front();
                            }
                            queue.push_back(ClickEvent {
                                x,
                                y,
                                pressed_ms: timestamp,
                                right,
                            });
                        }
                        previous[button as usize] = down;
                    }
                }
                thread::sleep(Duration::from_millis(4));
            }
        });
}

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
    spawn_cursor_thread(
        epoch,
        cursor_bounds,
        source_size,
        cursor.clone(),
        clicks.clone(),
        stop.clone(),
    );
    Ok(CaptureHandle {
        stats,
        cursor,
        clicks,
        source_size,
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

#[cfg(test)]
mod tests {
    use super::*;

    const RETINA_DISPLAY: CaptureRect = CaptureRect {
        x: 0,
        y: 0,
        width: 1728,
        height: 1117,
    };

    #[test]
    fn full_display_uses_the_entire_retina_image() {
        let target = CaptureTarget::Display {
            handle: 1,
            bounds: RETINA_DISPLAY,
        };
        assert_eq!(
            display_pixel_crop(&target, RETINA_DISPLAY, 3456, 2234).unwrap(),
            (0, 0, 3456, 2234)
        );
    }

    #[test]
    fn region_coordinates_are_scaled_from_points_to_retina_pixels() {
        let target = CaptureTarget::Region {
            display_handle: 1,
            display_bounds: RETINA_DISPLAY,
            region: CaptureRect {
                x: 100,
                y: 75,
                width: 640,
                height: 360,
            },
        };
        assert_eq!(
            display_pixel_crop(&target, RETINA_DISPLAY, 3456, 2234).unwrap(),
            (200, 150, 1280, 720)
        );
    }

    #[test]
    fn refresh_rates_are_rounded_and_validated() {
        assert_eq!(rounded_refresh_hz(59.94), Some(60));
        assert_eq!(rounded_refresh_hz(120.0), Some(120));
        assert_eq!(rounded_refresh_hz(0.0), None);
        assert_eq!(rounded_refresh_hz(f64::NAN), None);
        assert_eq!(rounded_refresh_hz(300.0), None);
    }
}
