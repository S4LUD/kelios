use super::*;

/// One enumerated native video mode.
#[derive(Debug, Clone, Copy)]
pub(super) struct NativeCandidate {
    pub(super) index: u32,
    pub(super) direct: bool,
    pub(super) kind_rank: u8,
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) fps: f32,
    pub(super) fps_num: u32,
    pub(super) fps_den: u32,
}

/// Collects RGB32/YUY2 (direct) plus MJPEG/H264 (decoder-assisted) native
/// video modes up to 1920 wide.
pub(super) fn collect_candidates(reader: &IMFSourceReader) -> Result<Vec<NativeCandidate>> {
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
pub(super) fn pick_best(cands: &[NativeCandidate], direct_only: bool) -> Option<NativeCandidate> {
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
pub(super) fn rgb_request(c: &NativeCandidate) -> Result<IMFMediaType> {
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
pub(super) fn processing_reader(source: &IMFMediaSource) -> Result<IMFSourceReader> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 2).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .context("video processing flag failed")?;
        attrs.SetUINT32(&MF_LOW_LATENCY, 1)
            .context("low latency flag failed")?;
        MFCreateSourceReaderFromMediaSource(source, Some(&attrs))
            .context("processing source reader failed")
    }
}

pub(super) fn native_media_type(reader: &IMFSourceReader, index: u32) -> Result<IMFMediaType> {
    unsafe {
        reader
            .GetNativeMediaType(FIRST_VIDEO, index)
            .context("native media type vanished")
    }
}

/// Actual delivered format after selection: converter kind, size, stride.
/// Negative stride = bottom-up rows (typical for RGB32).
pub(super) fn current_format(reader: &IMFSourceReader) -> Result<(NativeFormat, u32, u32, i32)> {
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
pub(super) fn decode_frame(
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
            let yy = bytes[pair + if x.is_multiple_of(2) { 0 } else { 2 }] as i32;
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
pub(super) fn scale_native_bilinear(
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
pub(super) fn rgb32_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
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
pub(super) fn yuy2_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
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
pub(super) fn nv12_to_bgra(bytes: &[u8], w: u32, h: u32, stride: i32) -> Option<Vec<u8>> {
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
pub(super) fn scale_bgra_bilinear(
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
