use super::*;

const ARROW_POLY: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.0, 26.0),
    (6.5, 20.0),
    (10.0, 27.5),
    (13.0, 26.0),
    (9.5, 18.5),
    (16.0, 18.5),
];

/// Pointing-hand outline (link hover), fingertip hotspot at the origin.
const HAND_POLY: [(f32, f32); 15] = [
    (0.0, 0.0),
    (4.0, 0.0),
    (4.0, 10.0),
    (6.0, 12.0),
    (6.0, 21.0),
    (4.0, 24.0),
    (-4.0, 24.0),
    (-6.0, 21.0),
    (-6.0, 20.0),
    (-9.0, 18.0),
    (-9.0, 15.0),
    (-6.0, 13.0),
    (-5.0, 11.0),
    (-4.0, 10.0),
    (0.0, 10.0),
];

/// Text-caret outline (typing), hotspot at its center.
const IBEAM_POLY: [(f32, f32); 12] = [
    (-5.0, -12.0),
    (5.0, -12.0),
    (5.0, -9.0),
    (1.2, -9.0),
    (1.2, 9.0),
    (5.0, 9.0),
    (5.0, 12.0),
    (-5.0, 12.0),
    (-5.0, 9.0),
    (-1.2, 9.0),
    (-1.2, -9.0),
    (-5.0, -9.0),
];

/// Longest cursor outline (the hand); sizes the scratch buffer below.
const CURSOR_MAX_POINTS: usize = 15;

/// Oversize factor so the overlay hides the baked-in captured cursor.
const CURSOR_COVER: f32 = 1.15;

/// Composites a crisp cursor onto a contiguous BGRA `frame`.
///
/// `x`/`y` is the hotspot position in output pixels; `zoom_scale` scales
/// the cursor so it stays sharp and readable while zoomed (the reference
/// behavior: the cursor grows with the zoom instead of blurring with the
/// upscaled pixels). `pixel_scale` preserves the native apparent size on
/// Retina captures. `Hidden` draws nothing. Fully clipped — drawing
/// off-screen is a no-op. Out-of-bounds positions are ignored.
pub fn overlay_cursor(
    frame: &mut [u8],
    width: u32,
    height: u32,
    x: f32,
    y: f32,
    zoom_scale: f32,
    pixel_scale: f32,
    kind: CursorKind,
) {
    if kind == CursorKind::Hidden {
        return;
    }
    let expected = (width * height * 4) as usize;
    if frame.len() != expected || width == 0 || height == 0 {
        return;
    }
    let s = zoom_scale.clamp(1.0, 4.0) * pixel_scale.clamp(1.0, 4.0) * CURSOR_COVER;
    let stroke = 1.5 + 0.75 * s; // outline width, output px
    let (shx, shy) = (2.0 * s, 2.5 * s); // drop-shadow offset, output px
    let margin = stroke + shx.max(shy) + 1.0;

    // Scaled polygon in output pixels, hotspot at (x, y).
    let mut buf = [(0.0f32, 0.0f32); CURSOR_MAX_POINTS];
    let n = match kind {
        CursorKind::Arrow => scale_poly(&ARROW_POLY, &mut buf, x, y, s),
        CursorKind::Hand => scale_poly(&HAND_POLY, &mut buf, x, y, s),
        CursorKind::IBeam => scale_poly(&IBEAM_POLY, &mut buf, x, y, s),
        CursorKind::Hidden => return,
    };
    let poly = &buf[..n];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(px, py) in poly {
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    let x0 = ((min_x - margin).floor() as i32).max(0) as u32;
    let y0 = ((min_y - margin).floor() as i32).max(0) as u32;
    let x1 = ((max_x + margin).ceil() as i32).min(width as i32).max(0) as u32;
    let y1 = ((max_y + margin).ceil() as i32).min(height as i32).max(0) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    for py in y0..y1 {
        for px in x0..x1 {
            let cx = px as f32 + 0.5;
            let cy = py as f32 + 0.5;
            let inside = point_in_poly(cx, cy, &poly);
            let edge = dist_to_poly(cx, cy, &poly);
            let idx = ((py * width + px) * 4) as usize;
            if inside {
                // White fill.
                frame[idx] = 255;
                frame[idx + 1] = 255;
                frame[idx + 2] = 255;
                frame[idx + 3] = 255;
            } else if edge <= stroke {
                // Near-black outline.
                frame[idx] = 12;
                frame[idx + 1] = 12;
                frame[idx + 2] = 12;
                frame[idx + 3] = 255;
            } else {
                // Soft drop shadow behind the cursor body.
                let sx = cx - shx;
                let sy = cy - shy;
                if point_in_poly(sx, sy, &poly) || dist_to_poly(sx, sy, &poly) <= 1.0 {
                    blend_pixel(&mut frame[idx..idx + 4], 0, 0, 0, 110);
                }
            }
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
            if d <= -border {
                let s = (((py - y) * w + (px - x)) * 4) as usize;
                frame[idx..idx + 4].copy_from_slice(&pip[s..s + 4]);
            } else if d <= 0.0 {
                frame[idx] = INK.0;
                frame[idx + 1] = INK.1;
                frame[idx + 2] = INK.2;
                frame[idx + 3] = 255;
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

fn scale_poly<const N: usize>(
    src: &[(f32, f32); N],
    dst: &mut [(f32, f32)],
    x: f32,
    y: f32,
    s: f32,
) -> usize {
    for (i, &(px, py)) in src.iter().enumerate() {
        dst[i] = (x + px * s, y + py * s);
    }
    N
}

fn point_in_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> bool {
    // Even-odd rule.
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) {
            let intersect = xi + (xj - xi) * (y - yi) / (yj - yi);
            if x < intersect {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

fn dist_to_poly(x: f32, y: f32, poly: &[(f32, f32)]) -> f32 {
    let n = poly.len();
    let mut best = f32::INFINITY;
    for i in 0..n {
        let (ax, ay) = poly[i];
        let (bx, by) = poly[(i + 1) % n];
        best = best.min(dist_to_segment(x, y, ax, ay, bx, by));
    }
    best
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        ((px - ax) * dx + (py - ay) * dy) / len2
    };
    let t = t.clamp(0.0, 1.0);
    let cx = ax + dx * t - px;
    let cy = ay + dy * t - py;
    (cx * cx + cy * cy).sqrt()
}

#[cfg(test)]
mod tests;
