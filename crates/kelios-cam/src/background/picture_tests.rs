use super::*;
use kelios_project::{CameraFilter, CameraPicture};

fn frame(sequence: u64) -> CamFrame {
    CamFrame {
        data: [40, 80, 120, 255].repeat(64 * 32).into(),
        width: 64,
        height: 32,
        sequence,
    }
}

#[test]
fn neutral_bypasses_processing_and_each_filter_changes_color_without_mutating_capture() {
    let raw = frame(1);
    let original = raw.data.clone();
    let mut processor = PictureProcessor::default();
    assert!(Arc::ptr_eq(
        &processor.apply(&raw, CameraPicture::default()).data,
        &raw.data
    ));
    for (filter, _) in CameraFilter::ALL {
        let settings = CameraPicture {
            filter,
            ..Default::default()
        };
        let output = processor.apply(&raw, settings);
        if filter != CameraFilter::Original {
            assert_ne!(output.data, original);
        }
        assert_eq!((output.width, output.height, output.sequence), (64, 32, 1));
        assert!(output.data.as_chunks::<4>().0.iter().all(|v| v[3] == 255));
        if filter == CameraFilter::Monochrome {
            assert!(
                output
                    .data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|v| v[0] == v[1] && v[1] == v[2])
            );
        }
    }
    assert_eq!(raw.data, original);
}

#[test]
fn cache_invalidation_handles_settings_changes_reset_and_paused_camera() {
    let raw = frame(1);
    let mut compositor = BackgroundCompositor::default();
    let mut effects = CameraEffects::default();
    let original = compositor.render(&raw, None, &effects).unwrap();
    effects.picture.brightness = 40;
    let bright = compositor.render(&raw, None, &effects).unwrap();
    assert_ne!(bright.data, original.data);
    assert!(compositor.render(&raw, None, &effects).is_none());
    effects.picture.contrast = 20;
    let contrast = compositor.render(&raw, None, &effects).unwrap();
    assert_ne!(contrast.data, bright.data);
    effects.picture = CameraPicture::default();
    assert_eq!(
        compositor.render(&raw, None, &effects).unwrap().data,
        original.data
    );
    effects.picture.brightness = 40;
    effects.mirror = true;
    let mirrored = compositor.render(&raw, None, &effects).unwrap();
    assert_eq!(mirrored.data, bright.data);
}

#[test]
fn background_replacement_stays_unchanged_and_mask_input_is_original() {
    let raw = frame(1);
    let mask = PersonMask {
        frame: raw.clone(),
        alpha: Arc::new(
            (0..64 * 32)
                .map(|i| if i % 64 >= 32 { 255 } else { 0 })
                .collect(),
        ),
        updated_at: Instant::now(),
    };
    for background in [
        BackgroundEffect::Color([1, 2, 3]),
        BackgroundEffect::Blur,
        BackgroundEffect::Image(BackgroundImage {
            pixels: vec![4, 5, 6, 255].into(),
            width: 1,
            height: 1,
        }),
    ] {
        let mut compositor = BackgroundCompositor::default();
        let mut effects = CameraEffects {
            background,
            ..Default::default()
        };
        let original = compositor.render(&raw, Some(&mask), &effects).unwrap();
        effects.picture.filter = CameraFilter::Warm;
        let adjusted = compositor.render(&raw, Some(&mask), &effects).unwrap();
        for (i, (a, b)) in original
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .zip(adjusted.data.as_chunks::<4>().0.iter())
            .enumerate()
        {
            if i % 64 < 32 {
                assert_eq!(a, b);
            } else {
                assert_ne!(a, b);
            }
        }
        assert!(Arc::ptr_eq(&raw.data, &mask.frame.data));
    }
}

#[test]
fn neutral_transform_preserves_channels_and_sharpness_is_bounded() {
    let transform = PictureTransform::new(CameraPicture::default());
    for r in [0, 37, 128, 255] {
        for g in [0, 91, 255] {
            for b in [0, 163, 255] {
                assert_eq!(transform.color([r, g, b]), [r, g, b]);
            }
        }
    }
    let mut raw = frame(1);
    let mut data = raw.data.to_vec();
    data[100 * 4..100 * 4 + 3].fill(140);
    raw.data = data.into();
    let adjusted = PictureProcessor::default().apply(
        &raw,
        CameraPicture {
            sharpness: 100,
            ..Default::default()
        },
    );
    assert!(adjusted.data[400] > raw.data[400]);
    assert_eq!(adjusted.data[403], 255);
    assert_eq!(
        PictureProcessor::default()
            .apply(
                &raw,
                CameraPicture {
                    exposure: 101,
                    ..Default::default()
                }
            )
            .data,
        raw.data
    );
}

#[test]
fn compiled_transform_matches_shared_color_math_for_every_camera_control() {
    for (filter, _) in CameraFilter::ALL {
        for variant in 0..12 {
            let mut picture = CameraPicture {
                filter,
                ..Default::default()
            };
            let value = if variant % 2 == 0 { -100 } else { 100 };
            match variant / 2 {
                0 => picture.exposure = value,
                1 => picture.brightness = value,
                2 => picture.contrast = value,
                3 => picture.saturation = value,
                4 => picture.warmth = value,
                _ => {}
            }
            let transform = PictureTransform::new(picture);
            for i in 0..256u32 {
                let rgb = [i as u8, (i * 37) as u8, (i * 71) as u8];
                let reference = picture
                    .adjustments()
                    .color(rgb.map(|v| f64::from(v) / 255.0))
                    .map(|v| (v * 255.0).round() as u8);
                let actual = transform.color(rgb);
                for c in 0..3 {
                    assert!(
                        actual[c].abs_diff(reference[c]) <= 1,
                        "{picture:?}, {rgb:?}: {actual:?} vs {reference:?}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "Explicit camera picture timing; no device or application is opened"]
fn camera_picture_timing() {
    for (w, h, sharpness) in [
        (480, 270, 0),
        (480, 270, 50),
        (1280, 720, 0),
        (1280, 720, 50),
    ] {
        let mut processor = PictureProcessor::default();
        let mut raw = CamFrame {
            data: [40, 80, 120, 255].repeat(w * h).into(),
            width: w as u32,
            height: h as u32,
            sequence: 0,
        };
        let settings = CameraPicture {
            filter: CameraFilter::Natural,
            sharpness,
            ..Default::default()
        };
        processor.apply(&raw, settings);
        let mut timings = Vec::new();
        for sequence in 1..9 {
            raw.sequence = sequence;
            let start = Instant::now();
            processor.apply(&raw, settings);
            timings.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        timings.sort_by(f64::total_cmp);
        println!(
            "CAMERA_PICTURE {w}x{h} sharpness={sharpness}: median_ms={:.3} max_ms={:.3}",
            timings[4], timings[7]
        );
    }
}
