//! Person-aware spatial defocus. Foreground colors must not bloom into the room.
use super::*;

pub(super) fn background_blur(source: &[u8], width: u32, height: u32, alpha: &[u8]) -> Vec<u8> {
    let count = (width as usize).checked_mul(height as usize);
    if width == 0
        || height == 0
        || count != Some(alpha.len())
        || count.and_then(|n| n.checked_mul(4)) != Some(source.len())
    {
        return source.to_vec();
    }
    if alpha.iter().all(|&a| a == 0) || alpha.iter().all(|&a| a == 255) {
        return optics::defocus(source, width, height);
    }
    let scale = (320.0 / width.max(height) as f64).min(1.0);
    let w = (width as f64 * scale).round().max(1.0) as u32;
    let h = (height as f64 * scale).round().max(1.0) as u32;
    let (mut weighted, mut fallback) = sample(source, alpha, width, height, w, h);
    let radius = optics::blur_radius(w, h);
    for _ in 0..3 {
        weighted = pass(
            &pass(&weighted, w as usize, h as usize, radius, true),
            w as usize,
            h as usize,
            radius,
            false,
        );
        fallback = pixels::box_blur(&fallback, w, h, radius);
    }
    // Smoothly blend normalized foreground-free background samples into the
    // fallback inside deep foreground regions instead of a hard threshold step
    // that creates a visible contour halo around the face/hair.
    const FULL_WEIGHT: u64 = 4 * 255;
    for (pixel, value) in fallback.chunks_exact_mut(4).zip(weighted) {
        let cov = value[3] as u64;
        if cov > 0 {
            for c in 0..3 {
                let bg = ((value[c] as u64 + cov / 2) / cov).min(255);
                if cov >= FULL_WEIGHT {
                    pixel[c] = bg as u8;
                } else {
                    let fb = pixel[c] as u64;
                    pixel[c] = ((bg * cov + fb * (FULL_WEIGHT - cov) + FULL_WEIGHT / 2)
                        / FULL_WEIGHT) as u8;
                }
            }
        }
        pixel[3] = 255;
    }
    // A final radius-1 smoothing pass on the low-res buffer eliminates grid
    // facet ramps before bilinear upscaling to full camera resolution.
    if w >= 4 && h >= 4 {
        fallback = pixels::box_blur(&fallback, w, h, 1);
    }
    optics::resize_region(&fallback, w, 0, 0, w, h, width, height)
}

fn sample(
    source: &[u8],
    alpha: &[u8],
    sw: u32,
    sh: u32,
    w: u32,
    h: u32,
) -> (Vec<[u32; 4]>, Vec<u8>) {
    let mut weighted = Vec::with_capacity(w as usize * h as usize);
    let mut fallback = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h {
        for x in 0..w {
            let (x0, x1) = (
                x as u64 * sw as u64 / w as u64,
                (x as u64 + 1) * sw as u64 / w as u64,
            );
            let (y0, y1) = (
                y as u64 * sh as u64 / h as u64,
                (y as u64 + 1) * sh as u64 / h as u64,
            );
            let (mut sums, mut normal) = ([0u64; 4], [0u64; 3]);
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let index = (yy * sw as u64 + xx) as usize;
                    let inverse = 255 - alpha[index] as u64;
                    // Downweight uncertain hair/shoulder pixels without changing the
                    // person's alpha. Mask motion and temporal behavior are untouched.
                    // Retain 16-bit coverage through every pass. Quantizing
                    // weights to 8 bits creates visible rims on soft masks.
                    let weight = inverse * inverse;
                    sums[3] += weight;
                    for c in 0..3 {
                        let color = source[index * 4 + c] as u64;
                        sums[c] += color * weight;
                        normal[c] += color;
                    }
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            weighted.push(sums.map(|v| ((v + n / 2) / n) as u32));
            fallback.extend(normal.map(|v| ((v + n / 2) / n) as u8));
            fallback.push(255);
        }
    }
    (weighted, fallback)
}

fn pass(input: &[[u32; 4]], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<[u32; 4]> {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let mut output = vec![[0; 4]; input.len()];
    for line in 0..lines {
        let at = |i: usize| {
            if horizontal {
                line * w + i
            } else {
                i * w + line
            }
        };
        let mut sums = [0u32; 4];
        for i in 0..=r.min(len - 1) {
            for c in 0..4 {
                sums[c] += input[at(i)][c];
            }
        }
        for i in 0..len {
            let n = ((i + r).min(len - 1) - i.saturating_sub(r) + 1) as u32;
            output[at(i)] = sums.map(|v| (v + n / 2) / n);
            if i >= r {
                for c in 0..4 {
                    sums[c] -= input[at(i - r)][c];
                }
            }
            if i + r + 1 < len {
                for c in 0..4 {
                    sums[c] += input[at(i + r + 1)][c];
                }
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bright_person_does_not_bleed_into_dark_background() {
        let (w, h) = (160, 90);
        let mut raw = [20, 40, 60, 255].repeat(w * h);
        let mut alpha = vec![0; w * h];
        for y in 0..h {
            for x in w / 2..w {
                raw[(y * w + x) * 4..][..3].fill(250);
                alpha[y * w + x] = 255;
            }
        }
        let original = raw.clone();
        let original_alpha = alpha.clone();
        let output = background_blur(&raw, w as u32, h as u32, &alpha);
        let ordinary = optics::defocus(&raw, w as u32, h as u32);
        let index = (h / 2 * w + w / 2 - 2) * 4;
        assert!(
            ordinary[index] > 50,
            "Fixture must demonstrate foreground-color bleed"
        );
        for c in 0..3 {
            assert!((output[index + c] as i16 - [20, 40, 60][c]).abs() <= 2);
        }
        let frame = CamFrame {
            width: w as u32,
            height: h as u32,
            data: raw.clone().into(),
            sequence: 1,
        };
        let composite = pixels::composite(&frame, &output, &alpha);
        assert_eq!(
            &composite[(h / 2 * w + w / 2 + 1) * 4..][..3],
            &[250, 250, 250]
        );
        assert_eq!(raw, original);
        assert_eq!(alpha, original_alpha);
    }
    #[test]
    fn constant_background_and_soft_mask_do_not_create_dark_or_bright_rims() {
        let (w, h) = (80, 45);
        let raw = [30, 80, 160, 255].repeat(w * h);
        let alpha: Vec<u8> = (0..w * h)
            .map(|i| ((i % w) * 255 / (w - 1)) as u8)
            .collect();
        let output = background_blur(&raw, w as u32, h as u32, &alpha);
        assert!(output.chunks_exact(4).all(|p| {
            p.iter()
                .zip([30i16, 80, 160, 255])
                .all(|(&a, b)| (a as i16 - b).abs() <= 2)
        }));
    }
    #[test]
    fn invalid_and_tiny_inputs_are_safe_and_full_masks_keep_existing_fallback() {
        assert!(background_blur(&[], 0, 0, &[]).is_empty());
        let raw = vec![40, 80, 120, 255];
        assert_eq!(background_blur(&raw, 1, 1, &[]), raw);
        for a in [0, 128, 255] {
            assert_eq!(background_blur(&raw, 1, 1, &[a]), raw);
        }
    }

    #[test]
    fn a_moving_person_leaves_no_previous_frame_color_trail() {
        let (w, h) = (160, 90);
        let render = |left: usize| {
            let mut raw = [20, 40, 60, 255].repeat(w * h);
            let mut alpha = vec![0; w * h];
            for y in 0..h {
                for x in left..left + 30 {
                    raw[(y * w + x) * 4..][..3].copy_from_slice(&[230, 180, 140]);
                    alpha[y * w + x] = 255;
                }
            }
            background_blur(&raw, w as u32, h as u32, &alpha)
        };
        let _old = render(25);
        let current = render(100);
        for x in 25..55 {
            assert_eq!(&current[(45 * w + x) * 4..][..3], &[20, 40, 60]);
        }
        assert_eq!(current, render(100));
    }
    #[test]
    #[ignore = "Synthetic person-aware blur timing, no camera or app launch"]
    fn camera_person_blur_timing() {
        for (w, h) in [(480, 270), (1280, 720)] {
            let raw: Vec<u8> = (0..w * h)
                .flat_map(|i| [(i % 251) as u8, 80, 140, 255])
                .collect();
            let alpha: Vec<u8> = (0..w * h)
                .map(|i| {
                    if (w / 3..w * 2 / 3).contains(&(i % w)) {
                        255
                    } else {
                        0
                    }
                })
                .collect();
            let start = Instant::now();
            for _ in 0..8 {
                std::hint::black_box(background_blur(&raw, w as u32, h as u32, &alpha));
            }
            eprintln!(
                "{w}x{h} person-aware blur: {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.0 / 8.0
            );
        }
    }
}
