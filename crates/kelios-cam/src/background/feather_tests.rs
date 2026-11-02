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

#[test]
fn guided_feather_aligns_transition_band_to_face_color_boundary_and_tightens_fringe() {
    use super::super::*;
    let (w, h) = (64usize, 32usize);
    let mut data = vec![0u8; w * h * 4];
    let mut alpha = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let fg_color = x >= 32;
            let rgb = if fg_color { [180, 190, 220, 255] } else { [20, 25, 30, 255] };
            data[(y * w + x) * 4..][..4].copy_from_slice(&rgb);
            // Simulate a coarse upscaled mask that spilled 1px into the dark background at x=31.
            alpha[y * w + x] = if x >= 33 {
                255
            } else if x >= 31 {
                96
            } else {
                0
            };
        }
    }
    let frame = CamFrame {
        data: data.into(),
        width: w as u32,
        height: h as u32,
        sequence: 1,
    };
    let mut feather = MaskFeather::default();
    feather.apply_guided(&mut alpha, &frame);
    let row = &alpha[16 * w..17 * w];
    assert!(row[..26].iter().all(|&v| v == 0));
    assert!(row[38..].iter().all(|&v| v == 255));
    // Background pixel x=31 (dark room color) gets tightened below foreground pixel x=32 (bright skin color).
    assert!(row[31] < row[32]);
    assert!(row.windows(2).all(|v| v[0] <= v[1]));
}

#[test]
fn guided_feather_removes_detached_background_ghosts_and_floating_clouds_above_hair() {
    use super::super::*;
    let (w, h) = (320usize, 240usize);
    let mut data = vec![0u8; w * h * 4];
    let mut alpha = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let in_person = (110..210).contains(&x) && (80..240).contains(&y);
            let in_hair_cloud = (120..200).contains(&x) && (40..74).contains(&y);
            let in_corner_fan = (10..70).contains(&x) && (170..235).contains(&y);
            let rgb = if in_person {
                [70, 90, 140, 255]
            } else {
                [25, 30, 35, 255]
            };
            data[(y * w + x) * 4..][..4].copy_from_slice(&rgb);
            alpha[y * w + x] = if in_person {
                255
            } else if in_hair_cloud {
                150
            } else if in_corner_fan {
                220
            } else {
                0
            };
        }
    }
    let frame = CamFrame {
        data: data.into(),
        width: w as u32,
        height: h as u32,
        sequence: 1,
    };
    let mut feather = MaskFeather::default();
    feather.apply_guided(&mut alpha, &frame);
    // Floating cloud above hair (y = 50) and detached fan island in bottom-left are zeroed.
    assert_eq!(alpha[50 * w + 160], 0);
    assert_eq!(alpha[200 * w + 40], 0);
    // Main person interior remains solid 255.
    assert_eq!(alpha[160 * w + 160], 255);
}

#[test]
fn guided_feather_suppresses_hair_protrusion_and_boundary_flicker_across_frames() {
    use super::super::*;
    let (w, h) = (320usize, 240usize);
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let in_person = (110..210).contains(&x) && (80..240).contains(&y);
            let rgb = if in_person {
                [70, 90, 140, 255]
            } else {
                [25, 30, 35, 255]
            };
            data[(y * w + x) * 4..][..4].copy_from_slice(&rgb);
        }
    }
    let frame = CamFrame {
        data: data.into(),
        width: w as u32,
        height: h as u32,
        sequence: 1,
    };
    let make_alpha = |offset_x: usize, blip: bool, edge_val: u8| {
        let mut alpha = vec![0u8; w * h];
        for y in 0..h {
            for x in 0..w {
                if (110 + offset_x..210 + offset_x).contains(&x) && (80..240).contains(&y) {
                    alpha[y * w + x] = 255;
                } else if (109 + offset_x..211 + offset_x).contains(&x) && (79..240).contains(&y) {
                    alpha[y * w + x] = edge_val;
                } else if blip && (155 + offset_x..161 + offset_x).contains(&x) && (64..74).contains(&y) {
                    // Uncertain protrusion above hair.
                    alpha[y * w + x] = 170;
                }
            }
        }
        alpha
    };
    let mut feather = MaskFeather::default();
    let mut a1 = make_alpha(0, false, 198);
    feather.apply_guided(&mut a1, &frame);
    let mut a2 = make_alpha(0, true, 204);
    feather.apply_guided(&mut a2, &frame);
    // Uncertain protrusion above hair is stripped.
    assert_eq!(a2[66 * w + 158], 0);
    // Boundary pixel at (109, 150) does not flicker wildly when raw alpha shifts 198 -> 204.
    assert!(a1[150 * w + 109].abs_diff(a2[150 * w + 109]) <= 6);
    // Moving the subject by 30px right leaves zero contour lines at the old left edge (x = 108..115).
    let mut a3 = make_alpha(30, false, 200);
    feather.apply_guided(&mut a3, &frame);
    assert!(a3[150 * w + 105..150 * w + 120].iter().all(|&v| v == 0));
}
