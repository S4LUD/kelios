//! Spatial-only camera optics: no retained frames, delays or mask changes.
use super::*;

pub(super) fn defocus(source: &[u8], width: u32, height: u32) -> Vec<u8> {
    if width == 0 || height == 0 {
        return source.to_vec();
    }
    if (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        != Some(source.len())
    {
        return source.to_vec();
    }
    // Bound the work, not the frame cadence. Area downsampling suppresses
    // aliasing; three spatial box passes approximate a soft Gaussian kernel.
    let scale = (320.0 / width.max(height) as f64).min(1.0);
    let w = (width as f64 * scale).round().max(1.0) as u32;
    let h = (height as f64 * scale).round().max(1.0) as u32;
    let mut pixels = downsample(source, width, height, w, h);
    let radius = blur_radius(w, h);
    for _ in 0..3 {
        pixels = pixels::box_blur(&pixels, w, h, radius);
    }
    resize_region(&pixels, w, 0, 0, w, h, width, height)
}

pub(super) fn zoom_frame(frame: &CamFrame, percent: u16) -> CamFrame {
    if percent <= 100 || percent > 300 || frame.width == 0 || frame.height == 0 {
        return frame.clone();
    }
    if (frame.width as usize)
        .checked_mul(frame.height as usize)
        .and_then(|n| n.checked_mul(4))
        != Some(frame.data.len())
    {
        return frame.clone();
    }
    let w = ((u64::from(frame.width) * 100 / u64::from(percent)) as u32).max(1);
    let h = ((u64::from(frame.height) * 100 / u64::from(percent)) as u32).max(1);
    let data = resize_region(
        &frame.data,
        frame.width,
        (frame.width - w) / 2,
        (frame.height - h) / 2,
        w,
        h,
        frame.width,
        frame.height,
    );
    CamFrame {
        data: data.into(),
        ..frame.clone()
    }
}

pub(super) fn blur_radius(w: u32, h: u32) -> usize {
    (w.min(h) as usize / 24).max(1)
}

pub(super) fn downsample(source: &[u8], sw: u32, sh: u32, w: u32, h: u32) -> Vec<u8> {
    let mut output = vec![0; w as usize * h as usize * 4];
    for y in 0..h {
        let (y0, y1) = (
            y as u64 * sh as u64 / h as u64,
            (y as u64 + 1) * sh as u64 / h as u64,
        );
        for x in 0..w {
            let (x0, x1) = (
                x as u64 * sw as u64 / w as u64,
                (x as u64 + 1) * sw as u64 / w as u64,
            );
            let mut sums = [0u64; 4];
            for row in y0..y1 {
                for pixel in source
                    [((row * sw as u64 + x0) * 4) as usize..((row * sw as u64 + x1) * 4) as usize]
                    .chunks_exact(4)
                {
                    for c in 0..4 {
                        sums[c] += pixel[c] as u64;
                    }
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            let index = (y as usize * w as usize + x as usize) * 4;
            for c in 0..4 {
                output[index + c] = ((sums[c] + n / 2) / n) as u8;
            }
        }
    }
    output
}

fn linear_axis(source: u32, target: u32) -> Vec<(usize, usize, u32)> {
    (0..target)
        .map(|i| {
            let position = ((i as f64 + 0.5) * source as f64 / target as f64 - 0.5)
                .clamp(0.0, (source - 1) as f64);
            let lo = position.floor() as usize;
            (
                lo,
                (lo + 1).min(source as usize - 1),
                ((position - lo as f64) * 256.0).round() as u32,
            )
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resize_region(
    source: &[u8],
    stride: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let xs = linear_axis(w, out_w);
    let ys = linear_axis(h, out_h);
    let mut output = vec![0; out_w as usize * out_h as usize * 4];
    for (row, (y0, y1, wy)) in output.chunks_exact_mut(out_w as usize * 4).zip(ys) {
        let start0 = ((y as usize + y0) * stride as usize + x as usize) * 4;
        let start1 = ((y as usize + y1) * stride as usize + x as usize) * 4;
        let above = &source[start0..start0 + w as usize * 4];
        let below = &source[start1..start1 + w as usize * 4];
        for (pixel, &(x0, x1, wx)) in row.chunks_exact_mut(4).zip(&xs) {
            for c in 0..4 {
                let a = above[x0 * 4 + c] as u32 * (256 - wx) + above[x1 * 4 + c] as u32 * wx;
                let b = below[x0 * 4 + c] as u32 * (256 - wx) + below[x1 * 4 + c] as u32 * wx;
                pixel[c] = ((a * (256 - wy) + b * wy + 32768) >> 16) as u8;
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_zoom_shares_storage_and_crop_keeps_output_geometry() {
        let mut data = vec![0; 16 * 8 * 4];
        for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p.copy_from_slice(&[(i % 16 * 10) as u8, 20, 30, 255]);
        }
        let raw = CamFrame {
            width: 16,
            height: 8,
            data: data.into(),
            sequence: 42,
        };
        assert!(Arc::ptr_eq(&raw.data, &zoom_frame(&raw, 100).data));
        let zoom = zoom_frame(&raw, 200);
        assert_eq!((zoom.width, zoom.height, zoom.sequence), (16, 8, 42));
        assert_eq!(zoom.data.len(), raw.data.len());
        assert!(zoom.data[0] >= 40 && zoom.data[0] < 80);
        assert!(zoom.data.chunks_exact(4).all(|p| p[1..] == [20, 30, 255]));
        assert_eq!(raw.data[0], 0);
    }

    #[test]
    fn mirror_uses_the_same_center_crop_for_every_background_path() {
        let data: Vec<u8> = (0..17 * 9)
            .flat_map(|i| [(i % 17 * 10) as u8, 80, 140, 255])
            .collect();
        let raw = CamFrame {
            data: data.into(),
            width: 17,
            height: 9,
            sequence: 1,
        };
        let mask = PersonMask {
            alpha: vec![255; 17 * 9].into(),
            frame: raw.clone(),
            updated_at: Instant::now(),
        };
        let expected = mirrored_frame(&zoom_frame(&raw, 170));
        for background in [
            BackgroundEffect::None,
            BackgroundEffect::Blur,
            BackgroundEffect::Color([0, 0, 0]),
        ] {
            let output = BackgroundCompositor::default()
                .render(
                    &raw,
                    Some(&mask),
                    &CameraEffects {
                        background,
                        mirror: true,
                        zoom_percent: 170,
                        ..Default::default()
                    },
                )
                .unwrap();
            assert_eq!(output.data, expected.data);
        }
    }

    #[test]
    fn blur_spread_scales_with_resolution() {
        let make = |w: usize, h: usize| {
            let mut input = [0, 0, 0, 255].repeat(w * h);
            for y in 0..h {
                for x in w / 2..w {
                    input[(y * w + x) * 4..][..3].fill(255);
                }
            }
            defocus(&input, w as u32, h as u32)
        };
        let small = make(320, 180);
        let large = make(640, 360);
        for x in 130..190 {
            let a = small[(90 * 320 + x) * 4] as i16;
            let b = (large[(180 * 640 + x * 2) * 4] as i16
                + large[(180 * 640 + x * 2 + 1) * 4] as i16
                + 1)
                / 2;
            assert!((a - b).abs() <= 2, "resolution mismatch at {x}: {a} vs {b}");
        }
    }
    #[test]
    fn defocus_preserves_constant_color_and_small_frames() {
        for (w, h) in [(1, 1), (2, 1), (320, 180), (640, 360)] {
            let input = [25, 80, 140, 255].repeat(w * h);
            assert_eq!(defocus(&input, w as u32, h as u32), input);
        }
    }
    #[test]
    fn defocus_has_smooth_monotonic_spread_not_a_box_edge() {
        let mut data = [0, 0, 0, 255].repeat(320 * 180);
        for y in 0..180 {
            for x in 160..320 {
                data[(y * 320 + x) * 4..][..3].fill(255);
            }
        }
        let result = defocus(&data, 320, 180);
        let row = &result[90 * 320 * 4..][..320 * 4];
        let values: Vec<_> = row.chunks_exact(4).map(|p| p[0]).collect();
        assert!(values.windows(2).all(|v| v[0] <= v[1]));
        assert!(values[150] > 0 && values[169] < 255);
        assert_eq!(values[0], 0);
        assert_eq!(values[319], 255);
    }
    #[test]
    fn zoom_invalidates_paused_output_and_preserves_raw_mask_and_geometry() {
        let mut data = [20, 30, 40, 255].repeat(20 * 12);
        for (i, p) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[0] = (i % 20 * 10) as u8;
        }
        let raw = CamFrame {
            data: data.into(),
            width: 20,
            height: 12,
            sequence: 10,
        };
        let original = raw.data.clone();
        let mask = PersonMask {
            alpha: vec![255; 240].into(),
            frame: raw.clone(),
            updated_at: Instant::now(),
        };
        for effect in [
            BackgroundEffect::None,
            BackgroundEffect::Blur,
            BackgroundEffect::Color([90, 80, 70]),
            BackgroundEffect::Image(BackgroundImage {
                pixels: [50, 60, 70, 255].to_vec().into(),
                width: 1,
                height: 1,
            }),
        ] {
            let mut compositor = BackgroundCompositor::default();
            let mut settings = CameraEffects {
                background: effect,
                ..Default::default()
            };
            let base = compositor.render(&raw, Some(&mask), &settings).unwrap();
            settings.zoom_percent = 200;
            let zoom = compositor.render(&raw, Some(&mask), &settings).unwrap();
            assert_eq!(zoom.data, zoom_frame(&base, 200).data);
            assert_eq!((zoom.width, zoom.height), (20, 12));
            assert!(zoom.sequence > base.sequence);
            assert!(compositor.render(&raw, Some(&mask), &settings).is_none());
            assert_eq!(raw.data, original);
            assert!(mask.alpha.iter().all(|&a| a == 255));
            settings.zoom_percent = 100;
            assert_eq!(
                compositor
                    .render(&raw, Some(&mask), &settings)
                    .unwrap()
                    .data,
                base.data
            );
        }
    }
    #[test]
    #[ignore = "Explicit synthetic optics timing; no camera or native windows"]
    fn camera_optics_timing() {
        for (w, h) in [(480, 270), (1280, 720)] {
            let data: Vec<u8> = (0..w * h)
                .flat_map(|i| [(i % 251) as u8, 80, 140, 255])
                .collect();
            let raw = CamFrame {
                width: w as u32,
                height: h as u32,
                data: data.into(),
                sequence: 1,
            };
            let start = Instant::now();
            for _ in 0..8 {
                std::hint::black_box(defocus(&raw.data, raw.width, raw.height));
            }
            let blur = start.elapsed().as_secs_f64() * 1000.0 / 8.0;
            let start = Instant::now();
            for _ in 0..8 {
                std::hint::black_box(zoom_frame(&raw, 200));
            }
            eprintln!(
                "{w}x{h}: blur {blur:.2} ms; zoom {:.2} ms",
                start.elapsed().as_secs_f64() * 1000.0 / 8.0
            );
        }
    }
}
