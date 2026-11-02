use super::*;

#[test]
fn prediction_does_not_cut_foreground_at_camera_edges() {
    let alpha = vec![255; 64 * 64];
    for (x, y) in [(-3.0, 20.0), (66.0, 20.0), (20.0, -3.0), (20.0, 66.0)] {
        assert_eq!(
            alpha_at(&alpha, 64, 64, x, y),
            255,
            "Unknown pixels outside the sensor must not punch holes in a cropped subject"
        );
    }
}

#[test]
fn repeated_texture_is_not_evidence_for_silhouette_motion() {
    let (mut reference, alpha) = pose(1, 0, 0);
    let (mut current, _) = pose(2, 0, 0);
    let texture = |shift: usize| {
        (0..128 * 256)
            .flat_map(|i| {
                let x = (i % 256 + shift) % 16;
                let y = (i / 256) % 16;
                let value = 40
                    + if (1..=2).contains(&(x / 4)) { 40 } else { 0 }
                    + if (1..=2).contains(&(y / 4)) { 40 } else { 0 };
                [value, value, value, 255]
            })
            .collect::<Vec<_>>()
    };
    reference.data = texture(0).into();
    current.data = texture(4).into();
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    assert!(
        MaskMotion::default().align(&current, &mask).is_none(),
        "Equally plausible repeated matches must not invent a new subject outline"
    );
}

#[test]
fn vertically_moving_cropped_torso_keeps_bottom_pixels_for_every_effect() {
    let cropped = |sequence, dy: i32| {
        let (mut frame, mut alpha) = pose(sequence, 0, dy);
        let mut pixels = frame.data.to_vec();
        for y in 0..128 {
            for x in 80..144 {
                if y as i32 - dy >= 24 {
                    alpha[y * 256 + x] = 255;
                    pixels[(y * 256 + x) * 4..][..4].copy_from_slice(&[
                        80 + x as u8 / 3,
                        100 + (y as i32 - dy) as u8 / 3,
                        160 + x as u8 / 4,
                        255,
                    ]);
                }
            }
        }
        frame.data = pixels.into();
        (frame, alpha)
    };
    let (reference, alpha) = cropped(1, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    let (raw, truth) = cropped(2, -8);
    let mut motion = MaskMotion::default();
    let aligned = motion
        .align(&raw, &mask)
        .expect("The upward motion is observable");
    for x in 96..128 {
        assert_eq!(aligned[127 * 256 + x], 255, "No bottom-edge wedge at {x}");
    }
    for background in [
        BackgroundEffect::Color([255, 0, 255]),
        BackgroundEffect::Blur,
        BackgroundEffect::Image(BackgroundImage {
            pixels: vec![0, 255, 0, 255].into(),
            width: 1,
            height: 1,
        }),
    ] {
        let settings = CameraEffects {
            background,
            mirror: false,
            ..Default::default()
        };
        let mut compositor = BackgroundCompositor::default();
        let output = compositor.render(&raw, Some(&mask), &settings).unwrap();
        for x in 96..128 {
            let offset = (127 * 256 + x) * 4;
            assert_eq!(
                &output.data[offset..offset + 4],
                &raw.data[offset..offset + 4]
            );
        }
        // Edge extension must not override a new inference that clears the area.
        let mut fresh_alpha = truth.clone();
        fresh_alpha[127 * 256 + 112] = 0;
        let fresh = PersonMask {
            frame: raw.clone(),
            alpha: Arc::new(fresh_alpha),
            updated_at: Instant::now(),
        };
        let fresh_output = compositor.render(&raw, Some(&fresh), &settings).unwrap();
        assert_ne!(
            &fresh_output.data[(127 * 256 + 112) * 4..][..4],
            &raw.data[(127 * 256 + 112) * 4..][..4]
        );
    }
}

fn pose(sequence: u64, dx: i32, dy: i32) -> (CamFrame, Vec<u8>) {
    let (w, h) = (256usize, 128usize);
    let mut data = vec![0u8; w * h * 4];
    let mut alpha = vec![0; w * h];
    for y in 0..h {
        for x in 0..w {
            let (sx, sy) = (x as i32 - dx, y as i32 - dy);
            let person = (80..144).contains(&sx) && (24..104).contains(&sy);
            let rgb = if person {
                [80 + sx as u8 / 3, 100 + sy as u8 / 3, 160 + sx as u8 / 4]
            } else {
                [15, 20, 25]
            };
            data[(y * w + x) * 4..][..4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            alpha[y * w + x] = if person { 255 } else { 0 };
        }
    }
    (
        CamFrame {
            data: data.into(),
            width: w as u32,
            height: h as u32,
            sequence,
        },
        alpha,
    )
}

#[test]
fn moving_subject_edges_follow_current_pixels_in_both_directions() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    for (dx, dy) in [(12, 0), (-12, 0), (0, 8), (0, -8), (12, 8), (-12, -8)] {
        let (raw, truth) = pose(2, dx, dy);
        let mut motion = MaskMotion::default();
        let aligned = motion
            .align(&raw, &mask)
            .expect("Visible subject motion must be compensated");
        let error = |alpha: &[u8]| {
            alpha
                .iter()
                .zip(&truth)
                .filter(|(a, b)| (**a > 127) != (**b > 127))
                .count()
        };
        assert!(
            error(aligned) * 3 < error(&mask.alpha),
            "Motion ({dx},{dy}): warped error {}, stale error {}",
            error(aligned),
            error(&mask.alpha)
        );
        let center = ((64 + dy) as usize * 256 + (112 + dx) as usize) * 4;
        let composed = composite_color(&raw, [10, 20, 200], aligned);
        assert_eq!(
            &composed[center..center + 4],
            &raw.data[center..center + 4],
            "Use latest camera pixels, never the delayed inference image"
        );
    }
}

#[test]
fn stationary_masks_and_explicit_off_do_not_add_motion_or_change_capture() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference.clone(),
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    let (same, _) = pose(2, 0, 0);
    let mut motion = MaskMotion::default();
    assert!(motion.align(&same, &mask).is_none());
    assert!(motion.align(&reference, &mask).is_none());
    let invalid = PersonMask {
        alpha: Arc::new(vec![255]),
        ..mask.clone()
    };
    assert!(motion.align(&same, &invalid).is_none());
    let invalid = CamFrame {
        data: Arc::from([0u8; 4]),
        ..same.clone()
    };
    assert!(motion.align(&invalid, &mask).is_none());
    let mut compositor = BackgroundCompositor::default();
    let (current, _) = pose(3, 12, 0);
    let none = compositor
        .render(&current, Some(&mask), &CameraEffects::default())
        .unwrap();
    assert_eq!(none.data, current.data);
    assert_eq!(none.width, current.width);
    assert_eq!(none.height, current.height);
}

#[test]
fn exposure_changes_do_not_translate_a_stationary_cutout() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    for delta in [-10i16, 10] {
        let (mut raw, _) = pose(2, 0, 0);
        let mut pixels = raw.data.to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            for value in &mut pixel[..3] {
                *value = (i16::from(*value) + delta).clamp(0, 255) as u8;
            }
        }
        raw.data = pixels.into();
        let mut motion = MaskMotion::default();
        assert!(
            motion.align(&raw, &mask).is_none(),
            "Exposure {delta} must not move the silhouette"
        );
    }
}

#[test]
fn stationary_sensor_noise_does_not_warp_the_contour() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    for sequence in 2..12 {
        let (mut raw, _) = pose(sequence, 0, 0);
        let mut pixels = raw.data.to_vec();
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let noise = ((index as u64 * 17 + sequence * 13) % 5) as i16 - 2;
            for channel in &mut pixel[..3] {
                *channel = (i16::from(*channel) + noise).clamp(0, 255) as u8;
            }
        }
        raw.data = pixels.into();
        let mut motion = MaskMotion::default();
        assert!(
            motion.align(&raw, &mask).is_none(),
            "Do not warp stationary camera noise, frame {sequence}"
        );
    }
}

#[test]
fn localized_background_fan_motion_near_shoulder_does_not_warp_stationary_head() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    let (mut raw, _) = pose(2, 0, 0);
    let mut pixels = raw.data.to_vec();
    // Realistic indoor sensor noise (+-6 levels) across the stationary frame,
    // plus a localized moving object (e.g. spinning fan) near the lower-left shoulder.
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = index % 256;
        let y = index / 256;
        let noise = ((index as u64 * 31 + 19) % 13) as i16 - 6;
        for channel in &mut pixel[..3] {
            *channel = (i16::from(*channel) + noise).clamp(0, 255) as u8;
        }
        if (68..84).contains(&x) && (88..104).contains(&y) {
            pixel[0] = 200;
            pixel[1] = 210;
            pixel[2] = 220;
        }
    }
    raw.data = pixels.into();
    let mut motion = MaskMotion::default();
    assert!(
        motion.align(&raw, &mask).is_none(),
        "Localized fan/shoulder disturbance must not warp a stationary head silhouette"
    );
}

#[test]
fn all_effects_share_the_same_corrected_mask_and_cache_repeated_frames() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    let (raw, _) = pose(2, 12, 0);
    let original = raw.data.clone();
    for effect in [
        BackgroundEffect::Color([10, 20, 200]),
        BackgroundEffect::Blur,
        BackgroundEffect::Image(BackgroundImage {
            pixels: vec![200, 20, 10, 255].into(),
            width: 1,
            height: 1,
        }),
    ] {
        let mut tracker = MaskMotion::default();
        let alpha = tracker.align(&raw, &mask).unwrap();
        let expected = match &effect {
            BackgroundEffect::Color(rgb) => composite_color(&raw, *rgb, alpha),
            BackgroundEffect::Blur => {
                composite(&raw, &defocus::background_blur(&raw.data, raw.width, raw.height,alpha), alpha)
            }
            BackgroundEffect::Image(image) => {
                composite(&raw, &scale_cover(image, raw.width, raw.height), alpha)
            }
            _ => unreachable!(),
        };
        let mut compositor = BackgroundCompositor::default();
        let settings = CameraEffects {
            background: effect,
            mirror: false,
            ..Default::default()
        };
        let output = compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert_eq!(output.data.as_ref(), expected.as_slice());
        assert!(compositor.render(&raw, Some(&mask), &settings).is_none());
        assert_eq!(raw.data, original);
        let cached = tracker.result.as_ptr();
        tracker.align(&raw, &mask).unwrap();
        assert_eq!(tracker.result.as_ptr(), cached);
    }
}

#[test]
fn mask_history_does_not_retain_a_low_contrast_previous_pose() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let planar = |frame: &CamFrame| {
        let mut rgb = vec![0.0; count * 3];
        for y in 0..MODEL_HEIGHT {
            for x in 0..MODEL_WIDTH {
                let foreground = frame.data[((y / 2) * 256 + x) * 4] > 50;
                let value = if foreground {
                    22.0 / 255.0
                } else {
                    20.0 / 255.0
                };
                for channel in 0..3 {
                    rgb[channel * count + y * MODEL_WIDTH + x] = value;
                }
            }
        }
        rgb
    };
    let (old, old_alpha) = pose(1, 0, 0);
    let (new, new_alpha) = pose(2, 12, 0);
    let expand = |alpha: Vec<u8>| {
        (0..count)
            .map(|i| f32::from(alpha[(i / MODEL_WIDTH / 2) * 256 + i % MODEL_WIDTH]) / 255.0)
            .collect::<Vec<_>>()
    };
    let mut filter = MaskStabilizer::default();
    filter.update(expand(old_alpha).into_iter(), &planar(&old), Duration::ZERO);
    filter.update(
        expand(new_alpha).into_iter(),
        &planar(&new),
        Duration::from_millis(16),
    );
    assert!(
        filter.alpha[128 * MODEL_WIDTH + 82] < 0.2,
        "Do not preserve the old left silhouette for 80+ ms"
    );
    assert!(
        filter.alpha[128 * MODEL_WIDTH + 150] > 0.8,
        "New head edge must not slowly fade in"
    );
}

#[test]
fn compensation_preserves_mirroring_and_a_new_mask_replaces_the_prediction() {
    let (old, alpha) = pose(1, 0, 0);
    let (raw, truth) = pose(2, 12, 0);
    let now = Instant::now();
    let mask = PersonMask {
        frame: old,
        alpha: Arc::new(alpha),
        updated_at: now,
    };
    let settings = CameraEffects {
        background: BackgroundEffect::Color([10, 20, 200]),
        mirror: false,
        ..Default::default()
    };
    let mut compositor = BackgroundCompositor::default();
    let plain = compositor
        .render_at(&raw, Some(&mask), &settings, now)
        .unwrap();
    let mirrored = compositor
        .render_at(
            &raw,
            Some(&mask),
            &CameraEffects {
                mirror: true,
                ..settings.clone()
            },
            now,
        )
        .unwrap();
    let mut expected = plain.data.to_vec();
    mirror_bgra_in_place(&mut expected, raw.width, raw.height);
    assert_eq!(mirrored.data.as_ref(), expected.as_slice());
    let fresh = PersonMask {
        frame: raw.clone(),
        alpha: Arc::new(truth.clone()),
        updated_at: now,
    };
    let recovered = compositor
        .render_at(&raw, Some(&fresh), &settings, now)
        .unwrap();
    assert_eq!(
        recovered.data.as_ref(),
        composite_color(&raw, [10, 20, 200], &truth).as_slice()
    );
}

#[test]
#[ignore = "Synthetic camera-effect processing benchmark; no camera or app is opened"]
fn camera_mask_motion_timing() {
    let (reference, alpha) = pose(1, 0, 0);
    let mask = PersonMask {
        frame: reference,
        alpha: Arc::new(alpha),
        updated_at: Instant::now(),
    };
    let mut motion = MaskMotion::default();
    for (w, h) in [(256, 128), (1280, 720)] {
        let scale = |frame: CamFrame| CamFrame {
            data: image::imageops::resize(
                &image::RgbaImage::from_raw(frame.width, frame.height, frame.data.to_vec())
                    .unwrap(),
                w,
                h,
                image::imageops::FilterType::Triangle,
            )
            .into_raw()
            .into(),
            width: w,
            height: h,
            sequence: frame.sequence,
        };
        let mask = PersonMask {
            frame: scale(mask.frame.clone()),
            alpha: Arc::new(
                image::imageops::resize(
                    &image::GrayImage::from_raw(256, 128, mask.alpha.as_ref().clone()).unwrap(),
                    w,
                    h,
                    image::imageops::FilterType::Triangle,
                )
                .into_raw(),
            ),
            updated_at: mask.updated_at,
        };
        let mut timings = Vec::new();
        for sequence in 2..10 {
            let (frame, _) = pose(sequence, 12, 0);
            let frame = scale(frame);
            let start = Instant::now();
            motion.align(&frame, &mask);
            timings.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        timings.sort_by(f64::total_cmp);
        println!(
            "MASK_MOTION {w}x{h}: median_ms={:.3} max_ms={:.3}",
            timings[4], timings[7]
        );
    }
}
