use super::*;

pub(super) fn mirrored_frame(frame: &CamFrame) -> CamFrame {
    let mut pixels = frame.data.to_vec();
    mirror_bgra_in_place(&mut pixels, frame.width, frame.height);
    CamFrame {
        data: pixels.into(),
        width: frame.width,
        height: frame.height,
        sequence: frame.sequence,
    }
}

pub(super) fn mirror_bgra_in_place(pixels: &mut [u8], width: u32, height: u32) {
    let (width, height) = (width as usize, height as usize);
    if pixels.len() != width.saturating_mul(height).saturating_mul(4) {
        return;
    }
    for row in pixels.chunks_exact_mut(width * 4) {
        for x in 0..(width / 2) {
            let opposite = width - 1 - x;
            for channel in 0..4 {
                row.swap(x * 4 + channel, opposite * 4 + channel);
            }
        }
    }
}

pub(super) fn composite(frame: &CamFrame, background: &[u8], mask: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; frame.data.len()];
    for (index, alpha) in mask.iter().copied().enumerate() {
        let inverse = 255u16 - u16::from(alpha);
        let alpha = u16::from(alpha);
        let offset = index * 4;
        for channel in 0..3 {
            out[offset + channel] = ((u16::from(frame.data[offset + channel]) * alpha
                + u16::from(background[offset + channel]) * inverse
                + 127)
                / 255) as u8;
        }
        out[offset + 3] = 255;
    }
    out
}

pub(super) fn composite_color(frame: &CamFrame, rgb: [u8; 3], mask: &[u8]) -> Vec<u8> {
    let background = [rgb[2], rgb[1], rgb[0]];
    let mut out = vec![0u8; frame.data.len()];
    for (index, alpha) in mask.iter().copied().enumerate() {
        let inverse = 255u16 - u16::from(alpha);
        let alpha = u16::from(alpha);
        let offset = index * 4;
        for channel in 0..3 {
            out[offset + channel] = ((u16::from(frame.data[offset + channel]) * alpha
                + u16::from(background[channel]) * inverse
                + 127)
                / 255) as u8;
        }
        out[offset + 3] = 255;
    }
    out
}

pub(super) fn box_blur(source: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut horizontal = vec![0u8; source.len()];
    let mut output = vec![0u8; source.len()];
    for y in 0..h {
        let mut sums = [0u32; 3];
        for x in 0..w {
            let add = (x + radius).min(w - 1);
            if x == 0 {
                for xx in 0..=add {
                    for c in 0..3 {
                        sums[c] += source[(y * w + xx) * 4 + c] as u32;
                    }
                }
            } else {
                let previous_add = (x - 1 + radius).min(w - 1);
                if add > previous_add {
                    for c in 0..3 {
                        sums[c] += source[(y * w + add) * 4 + c] as u32;
                    }
                }
                if x > radius {
                    let remove = x - radius - 1;
                    for c in 0..3 {
                        sums[c] -= source[(y * w + remove) * 4 + c] as u32;
                    }
                }
            }
            let count = ((x + radius).min(w - 1) - x.saturating_sub(radius) + 1) as u32;
            for c in 0..3 {
                horizontal[(y * w + x) * 4 + c] = (sums[c] / count) as u8;
            }
            horizontal[(y * w + x) * 4 + 3] = 255;
        }
    }
    for x in 0..w {
        let mut sums = [0u32; 3];
        for y in 0..h {
            let add = (y + radius).min(h - 1);
            if y == 0 {
                for yy in 0..=add {
                    for c in 0..3 {
                        sums[c] += horizontal[(yy * w + x) * 4 + c] as u32;
                    }
                }
            } else {
                let previous_add = (y - 1 + radius).min(h - 1);
                if add > previous_add {
                    for c in 0..3 {
                        sums[c] += horizontal[(add * w + x) * 4 + c] as u32;
                    }
                }
                if y > radius {
                    let remove = y - radius - 1;
                    for c in 0..3 {
                        sums[c] -= horizontal[(remove * w + x) * 4 + c] as u32;
                    }
                }
            }
            let count = ((y + radius).min(h - 1) - y.saturating_sub(radius) + 1) as u32;
            for c in 0..3 {
                output[(y * w + x) * 4 + c] = (sums[c] / count) as u8;
            }
            output[(y * w + x) * 4 + 3] = 255;
        }
    }
    output
}

pub(super) fn scale_cover(image: &BackgroundImage, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let scale = (dst_w as f32 / image.width as f32).max(dst_h as f32 / image.height as f32);
    let visible_w = dst_w as f32 / scale;
    let visible_h = dst_h as f32 / scale;
    let x0 = (image.width as f32 - visible_w) * 0.5;
    let y0 = (image.height as f32 - visible_h) * 0.5;
    let mut output = vec![0u8; dst_w as usize * dst_h as usize * 4];
    for y in 0..dst_h as usize {
        let sy = (y0 + y as f32 / scale)
            .floor()
            .clamp(0.0, image.height as f32 - 1.0) as usize;
        for x in 0..dst_w as usize {
            let sx = (x0 + x as f32 / scale)
                .floor()
                .clamp(0.0, image.width as f32 - 1.0) as usize;
            let src = (sy * image.width as usize + sx) * 4;
            let dst = (y * dst_w as usize + x) * 4;
            output[dst..dst + 4].copy_from_slice(&image.pixels[src..src + 4]);
        }
    }
    output
}
