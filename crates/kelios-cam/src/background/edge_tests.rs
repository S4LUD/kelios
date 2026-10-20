use super::*;

#[test]
fn uncertain_edges_crossing_half_alpha_do_not_snap_between_inference_results() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let mut filter = MaskStabilizer::default();
    filter.update(vec![0.5; count].into_iter(), &rgb, Duration::ZERO);
    let mut minimum = 1.0f32;
    let mut maximum = 0.0f32;
    for frame in 0..60 {
        let probability = if frame % 2 == 0 { 0.48 } else { 0.52 };
        filter.update(
            vec![probability; count].into_iter(),
            &rgb,
            Duration::from_millis(16),
        );
        minimum = minimum.min(filter.alpha[count / 2]);
        maximum = maximum.max(filter.alpha[count / 2]);
    }
    assert!(
        maximum - minimum < 0.03,
        "Stationary half-alpha noise must not become contour flicker: {minimum}..{maximum}"
    );
    filter.update(
        vec![0.0; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    assert_eq!(
        filter.alpha[count / 2],
        0.0,
        "A real cleared mask must still clear immediately"
    );
}

#[test]
fn isolated_same_color_mask_speckles_are_cleaned_without_temporal_history() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let center = 128 * MODEL_WIDTH + 128;
    let rgb = vec![0.2; count * 3];
    for (base, speckle) in [(0.0, 1.0), (1.0, 0.0)] {
        let mut mask = vec![base; count];
        mask[center] = speckle;
        let mut filter = MaskStabilizer::default();
        filter.update(mask.into_iter(), &rgb, Duration::ZERO);
        assert_eq!(
            filter.alpha[center], base,
            "An unsupported single-pixel mask island/hole must not flash"
        );
    }
}

#[test]
fn real_color_boundaries_and_a_fresh_vacated_region_are_not_closed_over() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let center = 128 * MODEL_WIDTH + 128;
    let mut rgb = vec![0.2; count * 3];
    for channel in 0..3 {
        rgb[channel * count + center] = 0.8;
    }
    let mut mask = vec![0.0; count];
    mask[center] = 1.0;
    let mut filter = MaskStabilizer::default();
    filter.update(mask.into_iter(), &rgb, Duration::ZERO);
    assert_eq!(
        filter.alpha[center], 1.0,
        "Preserve a small real image feature"
    );
    filter.update(
        vec![0.0; count].into_iter(),
        &rgb,
        Duration::from_millis(16),
    );
    assert!(filter.alpha.iter().all(|&v| v == 0.0));
}

#[test]
fn a_fresh_one_pixel_vacated_strip_is_not_filled_or_held() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let rgb = vec![0.2; count * 3];
    let mut filter = MaskStabilizer::default();
    filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
    let mut current = vec![1.0; count];
    for y in 0..MODEL_HEIGHT {
        current[y * MODEL_WIDTH + 128] = 0.0;
    }
    filter.update(current.into_iter(), &rgb, Duration::from_millis(16));
    for y in 0..MODEL_HEIGHT {
        assert_eq!(
            filter.alpha[y * MODEL_WIDTH + 128],
            0.0,
            "Never close a newly vacated strip"
        );
        assert_eq!(filter.alpha[y * MODEL_WIDTH + 127], 1.0);
    }
}

#[test]
fn camera_brightness_noise_does_not_disable_uncertain_edge_stabilization() {
    let count = MODEL_WIDTH * MODEL_HEIGHT;
    let mut filter = MaskStabilizer::default();
    filter.update(
        vec![0.5; count].into_iter(),
        &vec![0.2; count * 3],
        Duration::ZERO,
    );
    let mut lo = 1.0f32;
    let mut hi = 0.0f32;
    for frame in 0..60 {
        let (probability, brightness) = if frame % 2 == 0 {
            (0.48, 0.2 - 12.0 / 255.0)
        } else {
            (0.52, 0.2 + 12.0 / 255.0)
        };
        filter.update(
            vec![probability; count].into_iter(),
            &vec![brightness; count * 3],
            Duration::from_millis(16),
        );
        lo = lo.min(filter.alpha[count / 2]);
        hi = hi.max(filter.alpha[count / 2]);
    }
    assert!(
        hi - lo < 0.03,
        "Brightness noise must not turn mask uncertainty into flicker: {lo}..{hi}"
    );
}
