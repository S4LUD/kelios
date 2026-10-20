use super::*;

#[test]
fn silhouette_gets_a_narrow_symmetric_soft_edge_without_fading_the_interior() {
    let (w, h) = (64, 32);
    let mut alpha = (0..w * h)
        .map(|i| if i % w >= 32 { 255 } else { 0 })
        .collect::<Vec<_>>();
    MaskFeather::default().apply(&mut alpha, w as u32, h as u32);
    let row = &alpha[16 * w..17 * w];
    assert_eq!(&row[28..36], &[0, 0, 16, 80, 175, 239, 255, 255]);
    assert!(row[..30].iter().all(|&v| v == 0));
    assert!(row[34..].iter().all(|&v| v == 255));
    assert!(row.windows(2).all(|v| v[0] <= v[1]));
}

#[test]
fn no_history_no_sensor_edge_holes_and_buffers_are_reused() {
    let mut feather = MaskFeather::default();
    let mut alpha = vec![255; 64 * 32];
    feather.apply(&mut alpha, 64, 32);
    assert!(alpha.iter().all(|&v| v == 255));
    let storage = feather.horizontal.as_ptr();
    alpha.fill(0);
    feather.apply(&mut alpha, 64, 32);
    assert!(
        alpha.iter().all(|&v| v == 0),
        "No silhouette retention after clearing"
    );
    assert_eq!(feather.horizontal.as_ptr(), storage);
    feather.apply(&mut alpha, 32, 64);
    assert!(alpha.iter().all(|&v| v == 0));
    let mut malformed = vec![123; 20];
    feather.apply(&mut malformed, 64, 32);
    assert_eq!(malformed, vec![123; 20]);
    feather.apply(&mut [], 0, 0);
}

#[test]
fn all_backgrounds_feather_alpha_but_never_blur_foreground_rgb() {
    use super::super::*;
    let (w, h) = (64usize, 32usize);
    let data = (0..w * h)
        .flat_map(|i| [i as u8, 80, 120, 255])
        .collect::<Vec<_>>();
    let frame = CamFrame {
        data: data.into(),
        width: w as u32,
        height: h as u32,
        sequence: 1,
    };
    let original = frame.data.clone();
    let mut alpha = (0..w * h)
        .map(|i| if i % w >= 32 { 255 } else { 0 })
        .collect::<Vec<_>>();
    MaskFeather::default().apply(&mut alpha, w as u32, h as u32);
    for background in [
        [20, 30, 40, 255].repeat(w * h),
        optics::defocus(&frame.data, frame.width, frame.height),
        scale_cover(
            &BackgroundImage {
                pixels: vec![60, 70, 80, 255].into(),
                width: 1,
                height: 1,
            },
            frame.width,
            frame.height,
        ),
    ] {
        let output = composite(&frame, &background, &alpha);
        let inside = (16 * w + 40) * 4;
        assert_eq!(&output[inside..inside + 4], &original[inside..inside + 4]);
        let outside = (16 * w + 20) * 4;
        assert_eq!(
            &output[outside..outside + 4],
            &background[outside..outside + 4]
        );
        let edge = (16 * w + 31) * 4;
        assert_ne!(&output[edge..edge + 3], &original[edge..edge + 3]);
        assert_ne!(&output[edge..edge + 3], &background[edge..edge + 3]);
        assert_eq!(output[edge + 3], 255);
    }
    assert_eq!(frame.data, original);
    let none = BackgroundCompositor::default()
        .render(&frame, None, &CameraEffects::default())
        .unwrap();
    assert_eq!(none.data, original);
}

#[test]
fn feather_stays_narrow_at_camera_resolutions_and_handles_horizontal_edges() {
    let mut feather = MaskFeather::default();
    for (w, h) in [(64usize, 32usize), (1280, 720), (1920, 1080)] {
        let boundary = h / 2;
        let mut alpha = (0..w * h)
            .map(|i| if i / w >= boundary { 255 } else { 0 })
            .collect::<Vec<_>>();
        feather.apply(&mut alpha, w as u32, h as u32);
        let support = 2 * w.min(h).div_ceil(720).clamp(1, 4);
        assert!(alpha[..(boundary - support) * w].iter().all(|&v| v == 0));
        assert!(alpha[(boundary + support) * w..].iter().all(|&v| v == 255));
        assert!(alpha[(boundary - 1) * w + w / 2] > 0);
        assert!(alpha[boundary * w + w / 2] < 255);
        assert!((1..h).all(|y| alpha[(y - 1) * w + w / 2] <= alpha[y * w + w / 2]));
    }
}
