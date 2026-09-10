//! Windows Media Foundation camera backend.
//!
//! No third-party capture libraries: devices are enumerated and read
//! through the OS MediaFoundation API via the official `windows` bindings
//! (the same approach as `kelios-capture`). Only raw uncompressed formats
//! are accepted (RGB32, else YUY2 with a hand-rolled converter), so no
//! JPEG decoder dependency is needed either.
//!
//! A capture thread keeps only the newest frame in a shared slot
//! (latest-wins, never blocks the recording pipeline) pre-scaled to the
//! PiP output size. A missing/busy device fails the *camera*, never the
//! recording.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

use anyhow::{Context, Result, bail};
use tracing::{info, warn};

use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::*,
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        },
    },
    core::*,
};

#[path = "background.rs"]
mod background;
pub use background::{
    BackgroundEffect, BackgroundImage, BackgroundSettings, load_background_image,
    spawn_background_pipeline,
};

/// First video stream index for the source reader.
const FIRST_VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Media-type-changed flag on read samples.
const TYPE_CHANGED: u32 = MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32;

/// A selectable camera.
#[derive(Debug, Clone)]
pub struct CameraDevice {
    /// Stable symbolic-link ID for capture selection.
    pub id: String,
    /// Human label, e.g. "Logi C270 HD WebCam".
    pub name: String,
}

/// Lists video-capture devices. Never fails: enumeration problems yield an
/// empty vec and the UI falls back to camera-off.
pub fn list_cameras() -> Vec<CameraDevice> {
    // Queries need COM on this thread; harmless when already initialized.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    match enumerate() {
        Ok(devices) => devices,
        Err(err) => {
            warn!("camera enumeration unavailable: {err:#}");
            Vec::new()
        }
    }
}

fn enumerate() -> Result<Vec<CameraDevice>> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 1).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .context("source-type filter failed")?;

        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut ptr, &mut count).context("MFEnumDeviceSources failed")?;
        if ptr.is_null() || count == 0 {
            return Ok(Vec::new());
        }
        let items = std::slice::from_raw_parts(ptr, count as usize);
        let mut out = Vec::new();
        for activate in items.iter().flatten() {
            let name = match get_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME) {
                Ok(n) => n,
                Err(_) => continue,
            };
            // The symbolic link is the stable open-by ID; fall back to the
            // friendly name when a driver omits it.
            let id = get_string(
                activate,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )
            .unwrap_or_else(|_| name.clone());
            if !name.is_empty() {
                out.push(CameraDevice { id, name });
            }
            // NOTE: no ShutdownObject here — nothing was activated, and on
            // an activated source it would shut the source itself down.
        }
        CoTaskMemFree(Some(ptr as *const core::ffi::c_void));
        Ok(out)
    }
}

fn get_string(activate: &IMFActivate, key: *const GUID) -> Result<String> {
    unsafe {
        let mut pwstr = PWSTR::null();
        let mut len = 0u32;
        activate
            .GetAllocatedString(key, &mut pwstr, &mut len)
            .context("string property missing")?;
        if pwstr.is_null() {
            bail!("null string property");
        }
        let s = pwstr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pwstr.0 as *const core::ffi::c_void));
        Ok(s)
    }
}

/// One decoded camera frame, pre-scaled to the PiP output size (BGRA).
#[derive(Debug, Clone)]
pub struct CamFrame {
    /// Immutable BGRA pixels. Cloning a frame is cheap and never copies the
    /// backing pixel buffer.
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    /// Monotonically increasing capture sequence for latest-frame consumers.
    pub sequence: u64,
}

/// Capture request: `None` device = first available camera.
#[derive(Debug, Clone)]
pub struct CamRequest {
    pub device_id: Option<String>,
    /// Output width in pixels.
    pub target_width: u32,
    /// PiP output height px. The source is center-cropped to this aspect.
    pub target_height: u32,
    /// Mirror horizontally (front-camera feel).
    pub mirror: bool,
    /// Skip the direct raw path and force decoder-assisted modes
    /// (diagnostics / power-user override; falls back to direct).
    pub prefer_encoded: bool,
}

/// Latest decoded frame (replaced wholesale per frame; engine clones).
pub type CamSlot = Arc<Mutex<Option<CamFrame>>>;

/// Resizes an already-decoded frame with the same aspect-fill bilinear path
/// used by native camera capture. This lets another consumer reuse the live
/// preview without reopening the physical camera.
pub fn resize_bgra_frame(frame: &CamFrame, width: u32, height: u32) -> Option<CamFrame> {
    if frame.width == 0
        || frame.height == 0
        || width == 0
        || height == 0
        || frame.data.len() != (frame.width as usize * frame.height as usize * 4)
    {
        return None;
    }
    let stride = i32::try_from(frame.width.checked_mul(4)?).ok()?;
    let data = scale_native_bilinear(
        &frame.data,
        NativeFormat::Rgb32,
        frame.width,
        frame.height,
        stride,
        width,
        height,
        false,
    );
    Some(CamFrame {
        data: data.into(),
        width,
        height,
        sequence: frame.sequence,
    })
}

/// Spawns the capture thread. Returns `None` when no usable camera exists
/// (the recording proceeds without PiP); a busy/vanishing camera ends the
/// thread with a warning, never an error.
pub fn spawn_camera_capture(
    request: CamRequest,
    slot: CamSlot,
    stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    match std::thread::Builder::new()
        .name("kelios-cam".into())
        .spawn(move || {
            if let Err(err) = run_capture(&request, slot, &stop) {
                warn!("camera capture unavailable: {err:#}");
            }
        }) {
        Ok(join) => Some(join),
        Err(err) => {
            warn!("failed to spawn camera thread: {err}");
            None
        }
    }
}

/// Delivered native format we know how to convert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeFormat {
    Rgb32,
    Yuy2,
    Nv12,
}

fn run_capture(request: &CamRequest, slot: CamSlot, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup failed")?;
    }
    let result = run_capture_inner(request, slot, stop);
    unsafe {
        let _ = MFShutdown();
    }
    result
}

fn run_capture_inner(request: &CamRequest, slot: CamSlot, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let devices = enumerate()?;
        if devices.is_empty() {
            bail!("no video-capture devices found");
        }
        let picked = match request.device_id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => devices
                .iter()
                .find(|d| d.id == id)
                .context("selected camera not found")?,
            None => &devices[0],
        };
        info!("camera: opening {}", picked.name);

        // Re-enumerate activation objects to open the picked device: the
        // friendly list carries IDs only, and activation objects are
        // single-use.
        let activate = find_activation(&picked.id)?;
        let source: IMFMediaSource = activate
            .ActivateObject()
            .context("camera is busy or unavailable")?;
        // NOTE: no ShutdownObject — it would shut down the source itself.
        // Dropping `activate` releases the activator; `source` stays alive.

        // One reader with video processing enabled: direct raw modes
        // pass through untouched while compressed modes decode via the
        // inbox MJPEG/H264 MFTs. (A drop-and-recreate cycle wedges cheap
        // USB drivers, so both paths share this single reader.)
        let reader: IMFSourceReader = processing_reader(&source).context("source reader failed")?;

        // Phase 1: conversion-free raw path (RGB32, else YUY2), unless
        // the caller forces the decoder path for testing.
        let cands = collect_candidates(&reader)?;
        let direct = if request.prefer_encoded {
            None
        } else {
            pick_best(&cands, true)
        };
        if let Some(direct) = direct {
            reader
                .SetCurrentMediaType(
                    FIRST_VIDEO,
                    None,
                    &native_media_type(&reader, direct.index)?,
                )
                .context("failed to set camera format")?;
            info!(
                "camera: direct {} path",
                if direct.kind_rank == 0 {
                    "rgb32"
                } else {
                    "yuy2"
                }
            );
        } else if let Some(enc) = pick_best(&cands, false) {
            // Phase 2: decoder path — the processing reader converts to
            // RGB32 transparently (still native Windows components).
            info!("camera: decoder-assisted path (inbox MFT)");
            let req = rgb_request(&enc)?;
            reader
                .SetCurrentMediaType(FIRST_VIDEO, None, &req)
                .context("decoder-assisted format failed")?;
        } else {
            bail!("camera offers no usable format (RGB32/YUY2/MJPEG/H264)");
        }
        reader
            .SetStreamSelection(FIRST_VIDEO, true)
            .context("failed to select video stream")?;
        let actual = current_format(&reader)?;
        info!(
            "camera live: {} {}x{} ({})",
            picked.name,
            actual.1,
            actual.2,
            if actual.0 == NativeFormat::Rgb32 {
                "rgb32"
            } else {
                "yuy2"
            }
        );

        let dst_w = request.target_width.max(64);
        let dst_h = request.target_height.max(36);
        let mut failures = 0u32;
        let mut reads: u64 = 0;
        let mut pushed: u64 = 0;
        while !stop.load(Ordering::Relaxed) {
            let mut flags = 0u32;
            let mut sample: Option<IMFSample> = None;
            if reader
                .ReadSample(
                    FIRST_VIDEO,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample as *mut Option<IMFSample>),
                )
                .is_err()
            {
                failures += 1;
                if failures > 20 {
                    bail!("camera stopped responding");
                }
                continue;
            }
            failures = 0;
            reads += 1;
            if flags & TYPE_CHANGED != 0 {
                // Camera renegotiated mid-stream; re-read the actual type
                // next pass instead of decoding stale bytes.
                continue;
            }
            let Some(sample) = sample else { continue };
            let buffer = match sample.ConvertToContiguousBuffer() {
                Ok(b) => b,
                Err(_) => continue,
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut current = 0u32;
            if buffer.Lock(&mut ptr, None, Some(&mut current)).is_err() {
                continue;
            }
            let bytes = std::slice::from_raw_parts(ptr, current as usize);
            let frame = decode_frame(bytes, actual, dst_w, dst_h, request.mirror, pushed + 1);
            buffer.Unlock().ok();
            if let Some(frame) = frame {
                pushed += 1;
                *slot.lock().unwrap() = Some(frame);
            }
        }
        info!("camera stopped: {reads} samples read, {pushed} frames pushed");
        Ok(())
    }
}

/// Finds a fresh activation object for an endpoint ID.
fn find_activation(id: &str) -> Result<IMFActivate> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 1).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .context("source-type filter failed")?;
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut ptr, &mut count).context("MFEnumDeviceSources failed")?;
        if ptr.is_null() {
            bail!("no video-capture devices found");
        }
        let items = std::slice::from_raw_parts(ptr, count as usize);
        let mut found: Option<IMFActivate> = None;
        for activate in items.iter().flatten() {
            let link = get_string(
                activate,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )
            .unwrap_or_default();
            let friendly =
                get_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default();
            if link == id || friendly == id {
                found = Some(activate.clone());
                break;
            }
        }
        CoTaskMemFree(Some(ptr as *const core::ffi::c_void));
        found.context("selected camera not found")
    }
}

/// One enumerated native video mode.
#[derive(Debug, Clone, Copy)]
struct NativeCandidate {
    index: u32,
    direct: bool,
    kind_rank: u8,
    w: u32,
    h: u32,
    fps: f32,
    fps_num: u32,
    fps_den: u32,
}

/// Collects RGB32/YUY2 (direct) plus MJPEG/H264 (decoder-assisted) native
/// video modes up to 1920 wide.
fn collect_candidates(reader: &IMFSourceReader) -> Result<Vec<NativeCandidate>> {
    unsafe {
        let mut out = Vec::new();
        let mut index = 0u32;
        loop {
            let mt = match reader.GetNativeMediaType(FIRST_VIDEO, index) {
                Ok(mt) => mt,
                Err(_) => break,
            };
            index += 1;
            if mt.GetGUID(&MF_MT_MAJOR_TYPE).unwrap_or(GUID::zeroed()) != MFMediaType_Video {
                continue;
            }
            let subtype = match mt.GetGUID(&MF_MT_SUBTYPE) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let (direct, kind_rank) = if subtype == MFVideoFormat_RGB32 {
                (true, 0)
            } else if subtype == MFVideoFormat_YUY2 {
                (true, 1)
            } else if subtype == MFVideoFormat_MJPG {
                (false, 2)
            } else if subtype == MFVideoFormat_H264 {
                (false, 3)
            } else {
                continue;
            };
            let packed = mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
            let (w, h) = ((packed >> 32) as u32, packed as u32);
            if w < 160 || h < 90 || w > 1920 {
                continue;
            }
            let packed_rate = mt.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            let (num, den) = ((packed_rate >> 32) as u32, packed_rate as u32);
            let fps = if den == 0 {
                0.0
            } else {
                num as f32 / den as f32
            };
            out.push(NativeCandidate {
                index: index - 1,
                direct,
                kind_rank,
                w,
                h,
                fps,
                fps_num: num,
                fps_den: den,
            });
        }
        Ok(out)
    }
}

/// Best mode first: highest frame rate wins; ties prefer conversion-free
/// formats, then width closest to 1280. `direct_only` skips
/// decoder-assisted modes.
fn pick_best(cands: &[NativeCandidate], direct_only: bool) -> Option<NativeCandidate> {
    let mut best: Option<NativeCandidate> = None;
    for c in cands {
        if direct_only && !c.direct {
            continue;
        }
        let better = match best {
            Some(b) => {
                c.fps > b.fps + 0.5
                    || ((c.fps - b.fps).abs() <= 0.5
                        && (c.kind_rank, (c.w as i32 - 1280).abs())
                            < (b.kind_rank, (b.w as i32 - 1280).abs()))
            }
            None => true,
        };
        if better {
            best = Some(*c);
        }
    }
    best
}

/// Builds an RGB32 output request at the candidate's size/rate. With video
/// processing enabled the source reader inserts the inbox MJPEG/H264
/// decoder (still 100% native Windows components) transparently.
fn rgb_request(c: &NativeCandidate) -> Result<IMFMediaType> {
    unsafe {
        let mt = MFCreateMediaType().context("media type failed")?;
        mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .context("major type failed")?;
        mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .context("subtype failed")?;
        mt.SetUINT64(&MF_MT_FRAME_SIZE, ((c.w as u64) << 32) | c.h as u64)
            .context("frame size failed")?;
        let (num, den) = if c.fps_den == 0 {
            (30, 1)
        } else {
            (c.fps_num, c.fps_den)
        };
        mt.SetUINT64(&MF_MT_FRAME_RATE, ((num as u64) << 32) | den as u64)
            .context("frame rate failed")?;
        mt.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
            .context("interlace failed")?;
        Ok(mt)
    }
}

/// Creates a source reader with video processing enabled so decoder MFTs
/// can convert compressed camera formats to RGB32.
fn processing_reader(source: &IMFMediaSource) -> Result<IMFSourceReader> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 1).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .context("video processing flag failed")?;
        MFCreateSourceReaderFromMediaSource(source, Some(&attrs))
            .context("processing source reader failed")
    }
}

fn native_media_type(reader: &IMFSourceReader, index: u32) -> Result<IMFMediaType> {
    unsafe {
        reader
            .GetNativeMediaType(FIRST_VIDEO, index)
            .context("native media type vanished")
    }
}

/// Actual delivered format after selection: converter kind, size, stride.
/// Negative stride = bottom-up rows (typical for RGB32).
fn current_format(reader: &IMFSourceReader) -> Result<(NativeFormat, u32, u32, i32)> {
    unsafe {
        let mt = reader
            .GetCurrentMediaType(FIRST_VIDEO)
            .context("no current media type")?;
        let subtype = mt.GetGUID(&MF_MT_SUBTYPE).context("no subtype")?;
        let kind = if subtype == MFVideoFormat_RGB32 {
            NativeFormat::Rgb32
        } else if subtype == MFVideoFormat_YUY2 {
            NativeFormat::Yuy2
        } else if subtype == MFVideoFormat_NV12 {
            // Decoder MFTs (e.g. H264) often land here despite the RGB32
            // request; convert instead of bailing.
            NativeFormat::Nv12
        } else {
            bail!("camera delivers an unsupported format");
        };
        let packed = mt.GetUINT64(&MF_MT_FRAME_SIZE).context("no frame size")?;
        let (w, h) = ((packed >> 32) as u32, packed as u32);
        let stride = mt
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| s as i32)
            .unwrap_or_else(|_| match kind {
                NativeFormat::Rgb32 => w as i32 * 4,
                NativeFormat::Yuy2 => w as i32 * 2,
                // NV12 has a full-resolution Y plane and a half-height UV
                // plane, both using the luma row stride.
                NativeFormat::Nv12 => w as i32,
            });
        Ok((kind, w, h, stride))
    }
}

/// Decodes one locked source frame and scales it to the PiP output size.
/// Returns `None` on short/odd buffers instead of panicking.
fn decode_frame(
    bytes: &[u8],
    actual: (NativeFormat, u32, u32, i32),
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
    sequence: u64,
) -> Option<CamFrame> {
    let (kind, src_w, src_h, stride) = actual;
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return None;
    }
    validate_native_frame(bytes, kind, src_w, src_h, stride)?;
    let data = scale_native_bilinear(bytes, kind, src_w, src_h, stride, dst_w, dst_h, mirror);
    Some(CamFrame {
        data: data.into(),
        width: dst_w,
        height: dst_h,
        sequence,
    })
}

/// Validates the locked camera buffer once before the hot scaling loop.
fn validate_native_frame(
    bytes: &[u8],
    kind: NativeFormat,
    width: u32,
    height: u32,
    stride: i32,
) -> Option<()> {
    let (w, h, row) = (
        width as usize,
        height as usize,
        stride.unsigned_abs() as usize,
    );
    let required = match kind {
        NativeFormat::Rgb32 if row >= w.checked_mul(4)? => row.checked_mul(h)?,
        NativeFormat::Yuy2 if w % 2 == 0 && row >= w.checked_mul(2)? => row.checked_mul(h)?,
        NativeFormat::Nv12 if w % 2 == 0 && h % 2 == 0 && row >= w => {
            row.checked_mul(h)?.checked_add(row.checked_mul(h / 2)?)?
        }
        _ => return None,
    };
    (bytes.len() >= required).then_some(())
}

/// Samples a source pixel as BGRA without allocating a full-resolution
/// intermediate. The input has already been validated by
/// `validate_native_frame`.
fn native_pixel(
    bytes: &[u8],
    kind: NativeFormat,
    height: usize,
    stride: i32,
    x: usize,
    y: usize,
) -> [u8; 4] {
    let row = stride.unsigned_abs() as usize;
    let sy = if stride < 0 { height - 1 - y } else { y };
    match kind {
        NativeFormat::Rgb32 => {
            let offset = sy * row + x * 4;
            [bytes[offset], bytes[offset + 1], bytes[offset + 2], 255]
        }
        NativeFormat::Yuy2 => {
            let pair = sy * row + (x / 2) * 4;
            let yy = bytes[pair + if x % 2 == 0 { 0 } else { 2 }] as i32;
            let u = bytes[pair + 1] as i32 - 128;
            let v = bytes[pair + 3] as i32 - 128;
            let (r, g, b) = yuv_to_rgb(yy, u, v);
            [b, g, r, 255]
        }
        NativeFormat::Nv12 => {
            let y_size = row * height;
            let yy = bytes[sy * row + x] as i32;
            let uv = y_size + (sy / 2) * row + (x / 2) * 2;
            let u = bytes[uv] as i32 - 128;
            let v = bytes[uv + 1] as i32 - 128;
            let (r, g, b) = yuv_to_rgb(yy, u, v);
            [b, g, r, 255]
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn scale_native_bilinear(
    bytes: &[u8],
    kind: NativeFormat,
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> Vec<u8> {
    let (sw, sh, dw, dh) = (
        src_w as usize,
        src_h as usize,
        dst_w as usize,
        dst_h as usize,
    );
    // Aspect-fill with a centered source crop. This matches `object-fit:
    // cover` without asking the browser to resample every frame again.
    let src_aspect = sw as f32 / sh as f32;
    let dst_aspect = dw as f32 / dh as f32;
    let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > dst_aspect {
        let width = sh as f32 * dst_aspect;
        ((sw as f32 - width) * 0.5, 0.0, width, sh as f32)
    } else {
        let height = sw as f32 / dst_aspect;
        (0.0, (sh as f32 - height) * 0.5, sw as f32, height)
    };
    let (sx, sy) = (crop_w / dw as f32, crop_h / dh as f32);
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let gy = (crop_y + (y as f32 + 0.5) * sy - 0.5).clamp(0.0, sh as f32 - 1.0);
        let (y0, y1, fy) = (
            gy.floor() as usize,
            (gy.floor() as usize + 1).min(sh - 1),
            gy.fract(),
        );
        for x in 0..dw {
            let mut gx = (crop_x + (x as f32 + 0.5) * sx - 0.5).clamp(0.0, sw as f32 - 1.0);
            if mirror {
                gx = sw as f32 - 1.0 - gx;
            }
            let (x0, x1, fx) = (
                gx.floor() as usize,
                (gx.floor() as usize + 1).min(sw - 1),
                gx.fract(),
            );
            let samples = [
                native_pixel(bytes, kind, sh, stride, x0, y0),
                native_pixel(bytes, kind, sh, stride, x1, y0),
                native_pixel(bytes, kind, sh, stride, x0, y1),
                native_pixel(bytes, kind, sh, stride, x1, y1),
            ];
            let offset = (y * dw + x) * 4;
            for channel in 0..3 {
                let [a, b, c, d] = samples.map(|pixel| pixel[channel] as f32);
                out[offset + channel] =
                    (a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy)
                        .round()
                        .clamp(0.0, 255.0) as u8;
            }
            out[offset + 3] = 255;
        }
    }
    out
}

/// RGB32 (memory order B,G,R,A) to top-down BGRA, honoring stride sign.
#[cfg(test)]
fn rgb32_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    let row_bytes = w * 4;
    let stride_abs = stride.unsigned_abs() as usize;
    if stride_abs < row_bytes {
        return None;
    }
    if bytes.len() < stride_abs * h {
        return None;
    }
    let flip = stride < 0;
    let mut out = vec![0u8; row_bytes * h];
    for y in 0..h {
        let src_y = if flip { h - 1 - y } else { y };
        let from = src_y * stride_abs;
        out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(&bytes[from..from + row_bytes]);
    }
    Some(out)
}

/// YUY2 macropixels to top-down BGRA (BT.601, integer math).
#[cfg(test)]
fn yuy2_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    if w % 2 != 0 {
        return None;
    }
    let row_bytes = w * 2;
    let stride_abs = stride.unsigned_abs() as usize;
    if stride_abs < row_bytes || bytes.len() < stride_abs * h {
        return None;
    }
    let flip = stride < 0;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_y = if flip { h - 1 - y } else { y };
        let row = &bytes[src_y * stride_abs..];
        for x in (0..w).step_by(2) {
            let o = (y * w + x) * 4;
            let m = (x / 2) * 4;
            let y0 = row[m] as i32;
            let u = row[m + 1] as i32 - 128;
            let y1 = row[m + 2] as i32;
            let v = row[m + 3] as i32 - 128;
            let (r0, g0, b0) = yuv_to_rgb(y0, u, v);
            let (r1, g1, b1) = yuv_to_rgb(y1, u, v);
            out[o..o + 4].copy_from_slice(&[b0, g0, r0, 255]);
            out[o + 4..o + 8].copy_from_slice(&[b1, g1, r1, 255]);
        }
    }
    Some(out)
}

fn yuv_to_rgb(y: i32, u: i32, v: i32) -> (u8, u8, u8) {
    let c = y - 16;
    let r = (298 * c + 409 * v + 128) >> 8;
    let g = (298 * c - 100 * u - 208 * v + 128) >> 8;
    let b = (298 * c + 516 * u + 128) >> 8;
    (
        r.clamp(0, 255) as u8,
        g.clamp(0, 255) as u8,
        b.clamp(0, 255) as u8,
    )
}

/// NV12 (Y plane + interleaved UV half-plane) to top-down BGRA.
#[cfg(test)]
fn nv12_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || w % 2 != 0 || h % 2 != 0 {
        return None;
    }
    let stride_abs = stride.unsigned_abs() as usize;
    if stride_abs < w {
        return None;
    }
    let y_size = stride_abs * h;
    let uv_size = stride_abs * h / 2;
    if bytes.len() < y_size + uv_size {
        return None;
    }
    let flip = stride < 0;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let src_y = if flip { h - 1 - y } else { y };
        for x in 0..w {
            let yy = bytes[src_y * stride_abs + x] as i32;
            let uv_row = src_y / 2;
            let uv_off = y_size + uv_row * stride_abs + (x / 2) * 2;
            let u = bytes[uv_off] as i32 - 128;
            let v = bytes[uv_off + 1] as i32 - 128;
            let (r, g, b) = yuv_to_rgb(yy, u, v);
            let o = (y * w + x) * 4;
            out[o..o + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    Some(out)
}

/// Bilinear downscale (or upscale) of top-down BGRA, optionally mirrored.
#[cfg(test)]
fn scale_bgra_bilinear(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> Vec<u8> {
    let (sw, sh, dw, dh) = (
        src_w as usize,
        src_h as usize,
        dst_w as usize,
        dst_h as usize,
    );
    assert!(sw > 0 && sh > 0 && dw > 0 && dh > 0);
    assert_eq!(src.len(), sw * sh * 4);
    let sx = sw as f32 / dw as f32;
    let sy = sh as f32 / dh as f32;
    let mut out = vec![0u8; dw * dh * 4];
    for y in 0..dh {
        let gy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, sh as f32 - 1.0);
        let y0 = gy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = gy - y0 as f32;
        for x in 0..dw {
            let mut gx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, sw as f32 - 1.0);
            if mirror {
                gx = sw as f32 - 1.0 - gx;
            }
            let x0 = gx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = gx - x0 as f32;
            let o = (y * dw + x) * 4;
            for c in 0..4 {
                let a = src[(y0 * sw + x0) * 4 + c] as f32;
                let b = src[(y0 * sw + x1) * 4 + c] as f32;
                let cc = src[(y1 * sw + x0) * 4 + c] as f32;
                let d = src[(y1 * sw + x1) * 4 + c] as f32;
                out[o + c] = (a + (b - a) * fx + (cc - a) * fy + (a - b - cc + d) * fx * fy)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuy2_mid_gray_maps_to_gray() {
        // Y=126 U=128 V=128 ≈ neutral gray (BT.601: (126-16)*255/219 ≈ 128).
        let mut raw = Vec::new();
        for _ in 0..4 {
            raw.extend_from_slice(&[126, 128, 126, 128]);
        }
        let out = yuy2_to_bgra(&raw, 4, 2, 8).unwrap();
        assert_eq!(out.len(), 4 * 2 * 4);
        for px in out.chunks_exact(4) {
            assert!((px[0] as i16 - 128).abs() <= 2, "b={}", px[0]);
            assert!((px[1] as i16 - 128).abs() <= 2, "g={}", px[1]);
            assert!((px[2] as i16 - 128).abs() <= 2, "r={}", px[2]);
            assert_eq!(px[3], 255);
        }
    }

    #[test]
    fn yuy2_black_and_white_extremes() {
        // Y=16 → black, Y=235 → white (studio swing).
        let raw = [16, 128, 235, 128];
        let out = yuy2_to_bgra(&raw, 2, 1, 4).unwrap();
        assert!(out[0] <= 2 && out[1] <= 2 && out[2] <= 2, "black={out:?}");
        assert!(
            out[4] >= 253 && out[5] >= 253 && out[6] >= 253,
            "white={out:?}"
        );
    }

    #[test]
    fn yuy2_rejects_bad_buffers() {
        assert!(yuy2_to_bgra(&[0u8; 3], 2, 1, 4).is_none()); // short row
        assert!(yuy2_to_bgra(&[0u8; 4], 3, 1, 6).is_none()); // odd width
        assert!(yuy2_to_bgra(&[0u8; 8], 2, 1, 2).is_none()); // short stride
    }

    #[test]
    fn rgb_request_builds_sized_type() {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let c = NativeCandidate {
            index: 0,
            direct: false,
            kind_rank: 2,
            w: 1280,
            h: 720,
            fps: 30.0,
            fps_num: 30,
            fps_den: 1,
        };
        let mt = rgb_request(&c).unwrap();
        unsafe {
            assert_eq!(mt.GetGUID(&MF_MT_SUBTYPE).unwrap(), MFVideoFormat_RGB32);
            assert_eq!(
                mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(),
                ((1280u64) << 32) | 720
            );
        }
    }

    #[test]
    fn nv12_gray_and_extremes() {
        // 2x2 gray: Y=126 plane, U=V=128 pair.
        let raw = [126u8, 126, 126, 126, 128, 128];
        let out = nv12_to_bgra(&raw, 2, 2, 2).unwrap();
        assert_eq!(out.len(), 2 * 2 * 4);
        for px in out.chunks_exact(4) {
            assert!((px[0] as i16 - 128).abs() <= 2, "b={}", px[0]);
            assert_eq!(px[3], 255);
        }
        // Black then white rows.
        let raw = [16u8, 16, 235, 235, 128, 128];
        let out = nv12_to_bgra(&raw, 2, 2, 2).unwrap();
        assert!(out[0] <= 2 && out[2] <= 2);
        assert!(out[8] >= 253 && out[10] >= 253);
        assert!(nv12_to_bgra(&[0u8; 5], 2, 2, 2).is_none());
    }

    fn cand(index: u32, direct: bool, rank: u8, w: u32, h: u32, fps: f32) -> NativeCandidate {
        NativeCandidate {
            index,
            direct,
            kind_rank: rank,
            w,
            h,
            fps,
            fps_num: fps as u32,
            fps_den: 1,
        }
    }

    #[test]
    fn pick_best_prefers_fps_then_direct_then_size() {
        // Mirrors a C270-ish list: MJPEG 720p30 beats YUY2 720p10 and
        // YUY2 480p30; RGB 480p30 would beat YUY2 480p30.
        let cands = vec![
            cand(0, true, 1, 1280, 720, 10.0),  // YUY2 720p10
            cand(1, true, 1, 640, 480, 30.0),   // YUY2 480p30
            cand(2, false, 2, 1280, 720, 30.0), // MJPEG 720p30
        ];
        assert_eq!(pick_best(&cands, true).unwrap().index, 1);
        // Equal fps: conversion-free YUY2 480p beats decoded 720p (same
        // PiP pixels, fraction of the cost).
        assert_eq!(pick_best(&cands, false).unwrap().index, 1);
        let mut rgb = cands.clone();
        rgb.push(cand(3, true, 0, 640, 480, 30.0)); // RGB 480p30
        assert_eq!(pick_best(&rgb, true).unwrap().index, 3);
        assert_eq!(pick_best(&rgb, false).unwrap().index, 3);
        // Encoded-only cameras: MJPEG 720p30 over H264 1080p15, and the
        // direct-only query finds nothing.
        let enc_only = vec![
            cand(0, false, 3, 1920, 1080, 15.0),
            cand(1, false, 2, 1280, 720, 30.0),
        ];
        assert_eq!(pick_best(&enc_only, false).unwrap().index, 1);
        assert!(pick_best(&enc_only, true).is_none());
        assert!(pick_best(&[], true).is_none());
    }

    #[test]
    fn rgb32_negative_stride_flips_rows() {
        // 2x2: top row red, bottom row blue; negative stride = bottom-up.
        let top = [0u8, 0, 255, 255, 0, 0, 255, 255];
        let bottom = [255u8, 0, 0, 255, 255, 0, 0, 255];
        let mut raw = Vec::new();
        raw.extend_from_slice(&bottom);
        raw.extend_from_slice(&top);
        let out = rgb32_to_bgra(&raw, 2, 2, -8).unwrap();
        // Output top row must be red.
        assert_eq!(&out[0..4], &[0, 0, 255, 255]);
        assert_eq!(&out[8..12], &[255, 0, 0, 255]);
    }

    #[test]
    fn scaler_halves_and_mirrors() {
        // 4x1 gradient black→white.
        let mut src = Vec::new();
        for v in [0u8, 85, 170, 255] {
            src.extend_from_slice(&[v, v, v, 255]);
        }
        let half = scale_bgra_bilinear(&src, 4, 1, 2, 1, false);
        assert!(half[0] < half[4], "expected dark→light");
        let mirrored = scale_bgra_bilinear(&src, 4, 1, 2, 1, true);
        assert!(mirrored[0] > mirrored[4], "expected light→dark mirrored");
    }

    #[test]
    fn scaler_identity_on_same_size() {
        let src: Vec<u8> = (0..(8 * 8 * 4)).map(|i| (i % 251) as u8).collect();
        let out = scale_bgra_bilinear(&src, 8, 8, 8, 8, false);
        assert_eq!(out, src);
    }

    #[test]
    fn fused_decoder_scales_without_full_size_intermediate() {
        let mut raw = Vec::new();
        for _ in 0..8 {
            raw.extend_from_slice(&[10, 20, 30, 0]);
        }
        let frame = decode_frame(&raw, (NativeFormat::Rgb32, 4, 2, 16), 2, 1, false, 42).unwrap();
        assert_eq!((frame.width, frame.height, frame.sequence), (2, 1, 42));
        assert_eq!(&*frame.data, &[10, 20, 30, 255, 10, 20, 30, 255]);
    }

    #[test]
    fn fused_decoder_rejects_short_native_buffers() {
        assert!(decode_frame(&[0; 15], (NativeFormat::Rgb32, 2, 2, 8), 2, 1, false, 1,).is_none());
    }
}
