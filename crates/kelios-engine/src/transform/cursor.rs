use super::*;

const CURSOR_SIZE: usize = 32;
const CURSOR_ARROW: &[u8; CURSOR_SIZE * CURSOR_SIZE * 4] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cursor_arrow.rgba"));
const CURSOR_HAND: &[u8; CURSOR_SIZE * CURSOR_SIZE * 4] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cursor_hand.rgba"));
const CURSOR_IBEAM: &[u8; CURSOR_SIZE * CURSOR_SIZE * 4] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cursor_ibeam.rgba"));
const CURSOR_GRABBING: &[u8; CURSOR_SIZE * CURSOR_SIZE * 4] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cursor_grabbing.rgba"));
const CURSOR_PENCIL: &[u8; CURSOR_SIZE * CURSOR_SIZE * 4] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cursor_pencil.rgba"));

struct CursorSprite {
    rgba: &'static [u8; CURSOR_SIZE * CURSOR_SIZE * 4],
    hotspot: (f32, f32),
}

fn cursor_sprite(kind: CursorKind) -> Option<CursorSprite> {
    match kind {
        CursorKind::Arrow => Some(CursorSprite {
            rgba: CURSOR_ARROW,
            hotspot: (5.0, 5.0),
        }),
        CursorKind::Hand => Some(CursorSprite {
            rgba: CURSOR_HAND,
            hotspot: (11.0, 3.0),
        }),
        CursorKind::IBeam => Some(CursorSprite {
            rgba: CURSOR_IBEAM,
            hotspot: (16.0, 16.0),
        }),
        CursorKind::Grabbing => Some(CursorSprite {
            rgba: CURSOR_GRABBING,
            hotspot: (16.0, 16.0),
        }),
        CursorKind::Pencil => Some(CursorSprite {
            rgba: CURSOR_PENCIL,
            hotspot: (3.0, 29.0),
        }),
        CursorKind::Hidden => None,
    }
}

/// Composites a Lucide cursor onto a contiguous BGRA `frame`.
///
/// `x`/`y` is the hotspot position in output pixels; `zoom_scale` scales
/// the cursor so it stays sharp and readable while zoomed (the reference
/// behavior: the cursor grows with the zoom instead of blurring with the
/// upscaled pixels). `pixel_scale` preserves the native apparent size on
/// Retina captures. `Hidden` draws nothing. Fully clipped — drawing
/// off-screen is a no-op. Out-of-bounds positions are ignored.
#[expect(
    clippy::too_many_arguments,
    reason = "pixel compositor keeps frame geometry and cursor transform explicit at call sites"
)]
pub fn overlay_cursor(
    frame: &mut [u8],
    width: u32,
    height: u32,
    x: f32,
    y: f32,
    zoom_scale: f32,
    pixel_scale: f32,
    kind: CursorKind,
    size_percent: u16,
) {
    let expected = (width * height * 4) as usize;
    if frame.len() != expected || width == 0 || height == 0 {
        return;
    }
    let Some(sprite) = cursor_sprite(kind) else {
        return;
    };
    let scale = zoom_scale.clamp(1.0, 4.0) * pixel_scale.clamp(1.0, 4.0)
        * kelios_project::cursor_size_scale(size_percent) as f32;
    let left = x - sprite.hotspot.0 * scale;
    let top = y - sprite.hotspot.1 * scale;
    let rendered_size = CURSOR_SIZE as f32 * scale;
    let x0 = (left.floor() as i32).max(0) as u32;
    let y0 = (top.floor() as i32).max(0) as u32;
    let x1 = ((left + rendered_size).ceil() as i32).clamp(0, width as i32) as u32;
    let y1 = ((top + rendered_size).ceil() as i32).clamp(0, height as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        for px in x0..x1 {
            let source_x =
                (((px as f32 + 0.5 - left) / scale).floor() as usize).min(CURSOR_SIZE - 1);
            let source_y =
                (((py as f32 + 0.5 - top) / scale).floor() as usize).min(CURSOR_SIZE - 1);
            let source_index = (source_y * CURSOR_SIZE + source_x) * 4;
            let alpha = sprite.rgba[source_index + 3] as u32;
            if alpha == 0 {
                continue;
            }
            let inverse = 255 - alpha;
            let frame_index = ((py * width + px) * 4) as usize;
            // tiny-skia stores premultiplied RGBA; the frame is opaque BGRA.
            frame[frame_index] = (sprite.rgba[source_index + 2] as u32
                + frame[frame_index] as u32 * inverse / 255)
                .min(255) as u8;
            frame[frame_index + 1] = (sprite.rgba[source_index + 1] as u32
                + frame[frame_index + 1] as u32 * inverse / 255)
                .min(255) as u8;
            frame[frame_index + 2] = (sprite.rgba[source_index] as u32
                + frame[frame_index + 2] as u32 * inverse / 255)
                .min(255) as u8;
            frame[frame_index + 3] = 255;
        }
    }
}

/// Lifetime of one click ripple, ms (engine-epoch clock).
pub const RIPPLE_DURATION_MS: u64 = 450;

/// Composites an expanding click ripple onto a contiguous BGRA `frame`.
///
/// `x`/`y` is the press position in output pixels; `progress` runs 0
/// (press instant) to 1 (fully faded) — values outside `[0, 1)` draw
/// nothing. The ring expands with an ease-out curve while fading, so
/// clicks read clearly at any zoom level without obscuring content.
pub fn overlay_ripple(frame: &mut [u8], width: u32, height: u32, x: f32, y: f32, progress: f32) {
    if !(0.0..1.0).contains(&progress) {
        return;
    }
    let expected = (width * height * 4) as usize;
    if frame.len() != expected || width == 0 || height == 0 {
        return;
    }
    // Ease-out expansion 10 → 44 px with linear fade.
    let eased = 1.0 - (1.0 - progress).powi(3);
    let radius = 10.0 + 34.0 * eased;
    let alpha = (230.0 * (1.0 - progress)) as u8;
    let thickness = 3.0;
    let margin = radius + thickness + 2.0;

    let x0 = ((x - margin).floor() as i32).max(0) as u32;
    let y0 = ((y - margin).floor() as i32).max(0) as u32;
    let x1 = ((x + margin).ceil() as i32).min(width as i32).max(0) as u32;
    let y1 = ((y + margin).ceil() as i32).min(height as i32).max(0) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - x;
            let dy = py as f32 + 0.5 - y;
            let d = (dx * dx + dy * dy).sqrt();
            let idx = ((py * width + px) * 4) as usize;
            if (d - radius).abs() <= thickness * 0.5 {
                // White ring.
                blend_pixel(&mut frame[idx..idx + 4], 255, 255, 255, alpha);
            } else if (d - radius).abs() <= thickness * 0.5 + 1.5 {
                // Dark rim for contrast on light backgrounds.
                let rim = (alpha as u16 * 3 / 4) as u8;
                blend_pixel(&mut frame[idx..idx + 4], 10, 10, 10, rim);
            }
        }
    }
}

/// Composites a webcam PiP tile onto a contiguous BGRA `frame`.
///
/// `pip` is BGRA at exactly `w`×`h`, drawn with its top-left at (`x`,`y`)
/// inside a rounded rect with an ink outline (the sticker look). Pixels
/// outside the rounded rect keep the frame. Fully clipped.
#[expect(
    clippy::too_many_arguments,
    reason = "pixel compositor keeps destination and source rectangles explicit at call sites"
)]
pub fn overlay_pip(
    frame: &mut [u8],
    width: u32,
    height: u32,
    pip: &[u8],
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    radius: u32,
    border: u32,
) {
    if w == 0 || h == 0 || pip.len() != (w * h * 4) as usize {
        return;
    }
    if frame.len() != (width * height * 4) as usize {
        return;
    }
    // Ink outline, matching the UI sticker style.
    const INK: (u8, u8, u8) = (30, 30, 60);
    let (radius, border) = (radius as f32, border as f32);
    let x0 = x.min(width);
    let y0 = y.min(height);
    let x1 = (x + w).min(width);
    let y1 = (y + h).min(height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for py in y0..y1 {
        for px in x0..x1 {
            // Signed distance to the rounded rect (negative = inside).
            let lx = px as f32 - x as f32;
            let ly = py as f32 - y as f32;
            let qx = (lx - w as f32 * 0.5).abs() - (w as f32 * 0.5 - radius);
            let qy = (ly - h as f32 * 0.5).abs() - (h as f32 * 0.5 - radius);
            let ax = qx.max(0.0);
            let ay = qy.max(0.0);
            let d = (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - radius;
            let idx = ((py * width + px) * 4) as usize;
            let s = (((py - y) * w + (px - x)) * 4) as usize;
            let alpha=pip[s+3];
            if alpha==0 {continue;}
            if d <= -border {
                if alpha==255 {frame[idx..idx + 4].copy_from_slice(&pip[s..s + 4]);}
                else {blend_pixel(&mut frame[idx..idx+4],pip[s+2],pip[s+1],pip[s],alpha);}
            } else if d <= 0.0 {
                blend_pixel(&mut frame[idx..idx+4],INK.2,INK.1,INK.0,alpha);
            }
        }
    }
}

fn blend_pixel(px: &mut [u8], r: u8, g: u8, b: u8, alpha: u8) {
    // Source-over blend onto an opaque BGRA frame.
    let a = alpha as u32;
    let inv = 255 - a;
    px[0] = ((b as u32 * a + px[0] as u32 * inv) / 255) as u8;
    px[1] = ((g as u32 * a + px[1] as u32 * inv) / 255) as u8;
    px[2] = ((r as u32 * a + px[2] as u32 * inv) / 255) as u8;
    px[3] = 255;
}

#[cfg(test)]
mod tests;
