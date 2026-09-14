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

mod frame;
mod model;
mod session;
mod sources;

#[cfg(test)]
use frame::rounded_refresh_hz;
use frame::{
    capture_display, capture_window, display_for_rect, display_id, display_pixel_crop,
    display_refresh_hz, spawn_cursor_thread,
};
pub use model::{
    CaptureHandle, CaptureStats, CapturedFrame, ClickEvent, ClickQueue, CursorKind, CursorSample,
    send_drop_oldest,
};
pub use session::{capture_source_thumbnail, primary_refresh_hz, spawn_capture, target_refresh_hz};
pub use sources::{
    CaptureConfig, CaptureRect, CaptureSource, CaptureSourceKind, CaptureTarget,
    list_capture_sources, resolve_capture_target, resolve_region_target,
};

#[cfg(test)]
mod tests;
