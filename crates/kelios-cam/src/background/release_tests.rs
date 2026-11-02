use super::*;

#[test]
fn fresh_background_classification_clears_on_the_first_update_without_rgb_motion() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    for dt in [0, 8, 16, 33, 100, 249] {
        for probability in [0.0, 0.1, 0.2, 0.3, 0.49] {
            let mut filter = MaskStabilizer::default();
            filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
            filter.update(
                vec![probability; count].into_iter(),
                &rgb,
                Duration::from_millis(dt),
            );
            assert!(
                (filter.alpha[count / 2] - clean_alpha(probability)).abs() < 0.00001,
                "Fresh background must win immediately, probability {probability}, interval {dt} ms"
            );
        }
    }
}

#[test]
fn confident_foreground_does_not_fade_in_and_uncertain_edges_remain_smoothed() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let mut filter = MaskStabilizer::default();
    filter.update(vec![0.0; count].into_iter(), &rgb, Duration::ZERO);
    // Real image change: the person moved in, so foreground appears at once.
    let mut moved = rgb.clone();
    for value in &mut moved {
        *value += 0.3;
    }
    filter.update(
        vec![1.0; count].into_iter(),
        &moved,
        Duration::from_millis(16),
    );
    assert_eq!(filter.alpha[count / 2], 1.0);
    // No image change: a one-update flip is held back, a second one confirms.
    filter.clear();
    filter.update(vec![0.0; count].into_iter(), &rgb, Duration::ZERO);
    filter.update(
        vec![1.0; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    assert_eq!(filter.alpha[count / 2], 0.0, "A single unsupported flip is noise");
    filter.update(
        vec![1.0; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    assert_eq!(filter.alpha[count / 2], 1.0, "A persistent flip must not fade in");
    filter.clear();
    filter.update(vec![0.6; count].into_iter(), &rgb, Duration::ZERO);
    filter.update(
        vec![0.55; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    assert!(filter.alpha[count / 2] > clean_alpha(0.55));
    assert!(filter.alpha[count / 2] < clean_alpha(0.6));
}

#[test]
fn one_update_background_to_foreground_blip_without_image_change_never_reaches_the_mask() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let mut filter = MaskStabilizer::default();
    filter.update(vec![0.0; count].into_iter(), &rgb, Duration::ZERO);
    let mut blip = vec![0.0; count];
    for y in 100..140 {
        for x in 180..230 {
            blip[y * MODEL_WIDTH + x] = 1.0;
        }
    }
    let probe = 120 * MODEL_WIDTH + 200;
    filter.update(blip.into_iter(), &rgb, Duration::from_millis(33));
    assert_eq!(filter.alpha[probe], 0.0);
    filter.update(vec![0.0; count].into_iter(), &rgb, Duration::from_millis(33));
    assert_eq!(filter.alpha[probe], 0.0, "A one-update chair blip must never show");
}

#[test]
fn a_chair_that_merges_with_the_shirt_for_one_update_only_shows_a_thin_edge_band() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let person = |extra_to: usize| {
        let mut mask = vec![0.0; count];
        for y in 80..256 {
            for x in 60..extra_to {
                mask[y * MODEL_WIDTH + x] = 1.0;
            }
        }
        mask
    };
    let mut filter = MaskStabilizer::default();
    filter.update(person(140).into_iter(), &rgb, Duration::ZERO);
    filter.update(person(140).into_iter(), &rgb, Duration::from_millis(33));
    // The chair appears 100 px to the right of the body for one update.
    filter.update(person(240).into_iter(), &rgb, Duration::from_millis(33));
    let row = 200 * MODEL_WIDTH;
    assert!(filter.alpha[row + 200] < 0.05, "Far chair pixels are held back");
    filter.update(person(140).into_iter(), &rgb, Duration::from_millis(33));
    assert!(filter.alpha[row + 200] < 0.05, "The blip never persists");
    assert!(filter.alpha[row + 100] > 0.95, "The real body is untouched");
}

#[test]
fn all_backgrounds_clear_vacated_pixels_when_the_fresh_mask_arrives() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let mut filter = MaskStabilizer::default();
    filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
    filter.update(
        vec![0.0; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    let raw = CamFrame {
        data: vec![100, 90, 80, 255, 40, 50, 60, 255].into(),
        width: 2,
        height: 1,
        sequence: 1,
    };
    let now = Instant::now();
    let mut resizer = MaskResizer::default();
    let mut alpha = Vec::new();
    resizer.resize_into(&filter.alpha, 2, 1, &mut alpha);
    let previous = PersonMask {
        frame: raw.clone(),
        alpha: Arc::new(vec![255; 2]),
        updated_at: now,
    };
    let fresh_frame = CamFrame {
        sequence: 2,
        ..raw.clone()
    };
    let fresh = PersonMask {
        frame: fresh_frame.clone(),
        alpha: Arc::new(alpha),
        updated_at: now,
    };
    for effect in [
        BackgroundEffect::Color([10, 20, 30]),
        BackgroundEffect::Blur,
        BackgroundEffect::Image(BackgroundImage {
            pixels: vec![30, 20, 10, 255].into(),
            width: 1,
            height: 1,
        }),
    ] {
        let mut compositor = BackgroundCompositor::default();
        let settings = CameraEffects {
            background: effect.clone(),
            mirror: false,
            ..Default::default()
        };
        compositor
            .render_at(&raw, Some(&previous), &settings, now)
            .unwrap();
        let result = compositor
            .render_at(&fresh_frame, Some(&fresh), &settings, now)
            .unwrap();
        let expected = match effect {
            BackgroundEffect::Color(_) | BackgroundEffect::Image(_) => {
                vec![30, 20, 10, 255, 30, 20, 10, 255]
            }
            BackgroundEffect::Blur => optics::defocus(&fresh_frame.data, 2, 1),
            _ => unreachable!(),
        };
        assert_eq!(
            result.data.as_ref(),
            expected.as_slice(),
            "No previous-person opacity may remain"
        );
    }
}
