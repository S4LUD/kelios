use super::*;

#[test]
fn yuy2_mid_gray_maps_to_gray() {
    // Y=126 U=128 V=128 ≈ neutral gray (BT.601: (126-16)*255/219 ≈ 128).
    let mut raw = Vec::new();
    for _ in 0..4 {
        raw.extend_from_slice(&[126, 128, 126, 128]);
    }
    let out = yuy2_to_bgra(&raw, 4, 2, 8).unwrap();
    assert_eq!(out.len(), 4 * 2 * 4);
    for px in out.as_chunks::<4>().0 {
        assert!((px[0] as i16 - 128).abs() <= 2, "b={}", px[0]);
        assert!((px[1] as i16 - 128).abs() <= 2, "g={}", px[1]);
        assert!((px[2] as i16 - 128).abs() <= 2, "r={}", px[2]);
        assert_eq!(px[3], 255);
    }
}

#[test]
fn yuy2_black_and_white_extremes() {
    // Y=16 → black, Y=235 → white (studio swing).
    let raw = [16, 128, 235, 128];
    let out = yuy2_to_bgra(&raw, 2, 1, 4).unwrap();
    assert!(out[0] <= 2 && out[1] <= 2 && out[2] <= 2, "black={out:?}");
    assert!(
        out[4] >= 253 && out[5] >= 253 && out[6] >= 253,
        "white={out:?}"
    );
}

#[test]
fn yuy2_rejects_bad_buffers() {
    assert!(yuy2_to_bgra(&[0u8; 3], 2, 1, 4).is_none()); // short row
    assert!(yuy2_to_bgra(&[0u8; 4], 3, 1, 6).is_none()); // odd width
    assert!(yuy2_to_bgra(&[0u8; 8], 2, 1, 2).is_none()); // short stride
}

#[test]
fn rgb_request_builds_sized_type() {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let c = NativeCandidate {
        index: 0,
        direct: false,
        kind_rank: 2,
        w: 1280,
        h: 720,
        fps: 30.0,
        fps_num: 30,
        fps_den: 1,
    };
    let mt = rgb_request(&c).unwrap();
    unsafe {
        assert_eq!(mt.GetGUID(&MF_MT_SUBTYPE).unwrap(), MFVideoFormat_RGB32);
        assert_eq!(
            mt.GetUINT64(&MF_MT_FRAME_SIZE).unwrap(),
            ((1280u64) << 32) | 720
        );
    }
}

#[test]
fn nv12_gray_and_extremes() {
    // 2x2 gray: Y=126 plane, U=V=128 pair.
    let raw = [126u8, 126, 126, 126, 128, 128];
    let out = nv12_to_bgra(&raw, 2, 2, 2).unwrap();
    assert_eq!(out.len(), 2 * 2 * 4);
    for px in out.as_chunks::<4>().0 {
        assert!((px[0] as i16 - 128).abs() <= 2, "b={}", px[0]);
        assert_eq!(px[3], 255);
    }
    // Black then white rows.
    let raw = [16u8, 16, 235, 235, 128, 128];
    let out = nv12_to_bgra(&raw, 2, 2, 2).unwrap();
    assert!(out[0] <= 2 && out[2] <= 2);
    assert!(out[8] >= 253 && out[10] >= 253);
    assert!(nv12_to_bgra(&[0u8; 5], 2, 2, 2).is_none());
}

fn cand(index: u32, direct: bool, rank: u8, w: u32, h: u32, fps: f32) -> NativeCandidate {
    NativeCandidate {
        index,
        direct,
        kind_rank: rank,
        w,
        h,
        fps,
        fps_num: fps as u32,
        fps_den: 1,
    }
}

#[test]
fn pick_best_prefers_fps_then_direct_then_size() {
    // Mirrors a C270-ish list: MJPEG 720p30 beats YUY2 720p10 and
    // YUY2 480p30; RGB 480p30 would beat YUY2 480p30.
    let cands = vec![
        cand(0, true, 1, 1280, 720, 10.0),  // YUY2 720p10
        cand(1, true, 1, 640, 480, 30.0),   // YUY2 480p30
        cand(2, false, 2, 1280, 720, 30.0), // MJPEG 720p30
    ];
    assert_eq!(pick_best(&cands, true).unwrap().index, 1);
    // Equal fps: conversion-free YUY2 480p beats decoded 720p (same
    // PiP pixels, fraction of the cost).
    assert_eq!(pick_best(&cands, false).unwrap().index, 1);
    let mut rgb = cands.clone();
    rgb.push(cand(3, true, 0, 640, 480, 30.0)); // RGB 480p30
    assert_eq!(pick_best(&rgb, true).unwrap().index, 3);
    assert_eq!(pick_best(&rgb, false).unwrap().index, 3);
    // Encoded-only cameras: MJPEG 720p30 over H264 1080p15, and the
    // direct-only query finds nothing.
    let enc_only = vec![
        cand(0, false, 3, 1920, 1080, 15.0),
        cand(1, false, 2, 1280, 720, 30.0),
    ];
    assert_eq!(pick_best(&enc_only, false).unwrap().index, 1);
    assert!(pick_best(&enc_only, true).is_none());
    assert!(pick_best(&[], true).is_none());
}

#[test]
fn faster_decoded_mode_beats_low_frame_rate_raw_modes() {
    let cands = [cand(0,true,1,1280,720,5.0),cand(1,false,2,1280,720,30.0)];
    assert_eq!(pick_best(&cands, false).unwrap().index, 1);
}

#[test]
fn rgb32_negative_stride_flips_rows() {
    // 2x2: top row red, bottom row blue; negative stride = bottom-up.
    let top = [0u8, 0, 255, 255, 0, 0, 255, 255];
    let bottom = [255u8, 0, 0, 255, 255, 0, 0, 255];
    let mut raw = Vec::new();
    raw.extend_from_slice(&bottom);
    raw.extend_from_slice(&top);
    let out = rgb32_to_bgra(&raw, 2, 2, -8).unwrap();
    // Output top row must be red.
    assert_eq!(&out[0..4], &[0, 0, 255, 255]);
    assert_eq!(&out[8..12], &[255, 0, 0, 255]);
}

#[test]
fn scaler_halves_and_mirrors() {
    // 4x1 gradient black→white.
    let mut src = Vec::new();
    for v in [0u8, 85, 170, 255] {
        src.extend_from_slice(&[v, v, v, 255]);
    }
    let half = scale_bgra_bilinear(&src, 4, 1, 2, 1, false);
    assert!(half[0] < half[4], "expected dark→light");
    let mirrored = scale_bgra_bilinear(&src, 4, 1, 2, 1, true);
    assert!(mirrored[0] > mirrored[4], "expected light→dark mirrored");
}

#[test]
fn scaler_identity_on_same_size() {
    let src: Vec<u8> = (0..(8 * 8 * 4)).map(|i| (i % 251) as u8).collect();
    let out = scale_bgra_bilinear(&src, 8, 8, 8, 8, false);
    assert_eq!(out, src);
}

#[test]
fn fused_decoder_scales_without_full_size_intermediate() {
    let mut raw = Vec::new();
    for _ in 0..8 {
        raw.extend_from_slice(&[10, 20, 30, 0]);
    }
    let frame = decode_frame(&raw, (NativeFormat::Rgb32, 4, 2, 16), 2, 1, false, 42).unwrap();
    assert_eq!((frame.width, frame.height, frame.sequence), (2, 1, 42));
    assert_eq!(&*frame.data, &[10, 20, 30, 255, 10, 20, 30, 255]);
}

#[test]
fn fused_decoder_rejects_short_native_buffers() {
    assert!(decode_frame(&[0; 15], (NativeFormat::Rgb32, 2, 2, 8), 2, 1, false, 1,).is_none());
}
