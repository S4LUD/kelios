use super::*;

pub(super) fn display_id(target: &CaptureTarget) -> Result<CGDirectDisplayID> {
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
pub(super) fn display_pixel_crop(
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

pub(super) fn capture_display(target: &CaptureTarget, timestamp_ms: u64) -> Result<CapturedFrame> {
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

pub(super) fn capture_window(window_id: u32, timestamp_ms: u64) -> Result<CapturedFrame> {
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

pub(super) fn spawn_cursor_thread(
    epoch: Instant,
    bounds: CaptureRect,
    source_size: (u32, u32),
    cursor: Arc<Mutex<CursorSample>>,
    clicks: ClickQueue,
    suppressed: Arc<AtomicBool>,
    drawing_cursor: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
) {
    let _ = thread::Builder::new()
        .name("kelios-cursor-macos".into())
        .spawn(move || {
            let mut previous = [false; 2];
            let mut last_position: Option<(i32, i32)> = None;
            let mut dragging = false;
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
                    let button_states = [unsafe { CGEventSourceButtonState(1, 0) }, unsafe {
                        CGEventSourceButtonState(1, 1)
                    }];
                    let position = (x.round() as i32, y.round() as i32);
                    let moved = last_position.is_some_and(|last| last != position);
                    if !button_states[0] && !button_states[1] {
                        dragging = false;
                    } else if moved {
                        dragging = true;
                    }
                    last_position = Some(position);
                    *cursor.lock().unwrap_or_else(|value| value.into_inner()) = CursorSample {
                        primary_down: false,
                        typing_focus: None,
                        x,
                        y,
                        pixel_scale: cursor_pixel_scale,
                        // Zero is reserved for an unavailable sample.
                        updated_ms: timestamp.max(1),
                        kind: if inside && !suppressed.load(Ordering::Acquire) {
                            if drawing_cursor.load(Ordering::Acquire) {
                                CursorKind::Pencil
                            } else if dragging {
                                CursorKind::Grabbing
                            } else {
                                CursorKind::Arrow
                            }
                        } else {
                            CursorKind::Hidden
                        },
                    };
                    for (button, right) in [(0u32, false), (1u32, true)] {
                        let down = button_states[button as usize];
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
