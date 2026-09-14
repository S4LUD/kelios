use super::*;

fn gray_frame(w: u32, h: u32) -> Vec<u8> {
    vec![0x80; (w * h * 4) as usize]
}

fn is_white(px: &[u8]) -> bool {
    px[0] > 200 && px[1] > 200 && px[2] > 200
}

#[test]
fn draws_white_body_near_tip() {
    let (w, h) = (320, 200);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, 50.0, 60.0, 1.0, 1.0, CursorKind::Arrow);
    // Interior sample ≈ polygon centroid scaled by cover factor.
    let s = 1.0 * CURSOR_COVER;
    let ix = (50.0 + 8.4 * s) as u32;
    let iy = (60.0 + 20.0 * s) as u32;
    let idx = ((iy * w + ix) * 4) as usize;
    assert!(is_white(&frame[idx..idx + 4]), "cursor body not drawn");
}

#[test]
fn hand_draws_white_palm() {
    let (w, h) = (320, 200);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, 100.0, 60.0, 1.0, 1.0, CursorKind::Hand);
    // Palm interior: local (-1, 16) sits inside the hand polygon.
    let s = 1.0 * CURSOR_COVER;
    let ix = (100.0 - 1.0 * s) as u32;
    let iy = (60.0 + 16.0 * s) as u32;
    let idx = ((iy * w + ix) * 4) as usize;
    assert!(is_white(&frame[idx..idx + 4]), "hand body not drawn");
}

#[test]
fn ibeam_draws_white_stem() {
    let (w, h) = (320, 200);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, 100.0, 60.0, 1.0, 1.0, CursorKind::IBeam);
    // Stem center (the hotspot) must be lit.
    let idx = ((60 * w + 100) * 4) as usize;
    assert!(is_white(&frame[idx..idx + 4]), "ibeam stem not drawn");
}

#[test]
fn hidden_draws_nothing() {
    let (w, h) = (320, 200);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, 100.0, 60.0, 4.0, 1.0, CursorKind::Hidden);
    assert!(frame.iter().all(|&b| b == 0x80));
}

#[test]
fn cursor_grows_with_zoom() {
    let (w, h) = (640, 480);
    let count = |scale: f32| {
        let mut frame = gray_frame(w, h);
        overlay_cursor(
            &mut frame,
            w,
            h,
            100.0,
            100.0,
            scale,
            1.0,
            CursorKind::Arrow,
        );
        frame
            .chunks_exact(4)
            .filter(|px| is_white(px) || (px[0] < 0x40 && px[1] < 0x40 && px[2] < 0x40))
            .count()
    };
    let small = count(1.0);
    let big = count(4.0);
    assert!(small > 0, "nothing drawn at 1x");
    assert!(
        big > small * 4,
        "cursor did not grow with zoom ({small} → {big})"
    );
}

#[test]
fn cursor_preserves_apparent_size_on_retina_frames() {
    let (w, h) = (640, 480);
    let count = |pixel_scale: f32| {
        let mut frame = gray_frame(w, h);
        overlay_cursor(
            &mut frame,
            w,
            h,
            100.0,
            100.0,
            1.0,
            pixel_scale,
            CursorKind::Arrow,
        );
        frame
            .chunks_exact(4)
            .filter(|px| is_white(px) || (px[0] < 0x40 && px[1] < 0x40 && px[2] < 0x40))
            .count()
    };
    let standard = count(1.0);
    let retina = count(2.0);
    assert!(
        retina > standard * 3,
        "Retina cursor did not scale with its backing pixels ({standard} -> {retina})"
    );
}

#[test]
fn off_screen_is_noop() {
    let (w, h) = (160, 100);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, -500.0, -500.0, 4.0, 1.0, CursorKind::Hand);
    assert!(frame.iter().all(|&b| b == 0x80));
    // Partially clipped tip still draws without panicking.
    overlay_cursor(
        &mut frame,
        w,
        h,
        w as f32 - 2.0,
        h as f32 - 2.0,
        2.0,
        1.0,
        CursorKind::IBeam,
    );
}

#[test]
fn wrong_size_frame_is_ignored() {
    let mut frame = vec![0x80; 16];
    overlay_cursor(
        &mut frame,
        320,
        200,
        50.0,
        50.0,
        2.0,
        1.0,
        CursorKind::Arrow,
    );
    assert!(frame.iter().all(|&b| b == 0x80));
}

fn pip_tile(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut pip = Vec::with_capacity((w * h * 4) as usize);
    for _ in 0..w * h {
        pip.extend_from_slice(&rgba);
    }
    pip
}

#[test]
fn pip_pastes_center_and_keeps_corners() {
    let (w, h) = (200, 120);
    let mut frame = gray_frame(w, h);
    // Opaque red tile, big radius: center pasted, corners kept.
    overlay_pip(
        &mut frame,
        w,
        h,
        &pip_tile(60, 40, [0, 0, 255, 255]),
        50,
        30,
        60,
        40,
        12,
        3,
    );
    let center = ((50 * w + 80) * 4) as usize;
    assert_eq!(&frame[center..center + 4], &[0, 0, 255, 255]);
    // Far corner of the tile (outside the rounded rect) stays gray.
    let corner = ((30 * w + 50) * 4) as usize;
    assert_eq!(&frame[corner..corner + 4], &[0x80, 0x80, 0x80, 0x80]);
}

#[test]
fn pip_draws_ink_border_ring() {
    let (w, h) = (200, 120);
    let mut frame = gray_frame(w, h);
    overlay_pip(
        &mut frame,
        w,
        h,
        &pip_tile(60, 40, [0, 0, 255, 255]),
        50,
        30,
        60,
        40,
        12,
        3,
    );
    // Top edge middle: on the straight border band, not the tile.
    let edge = ((30 * w + 80) * 4) as usize;
    assert_eq!(&frame[edge..edge + 4], &[30, 30, 60, 255]);
}

#[test]
fn pip_clipped_and_bad_inputs_are_safe() {
    let (w, h) = (200, 120);
    let mut frame = gray_frame(w, h);
    // Half off-screen: draws without panicking, content stays aligned.
    overlay_pip(
        &mut frame,
        w,
        h,
        &pip_tile(60, 40, [0, 0, 255, 255]),
        170,
        100,
        60,
        40,
        12,
        3,
    );
    let inside = ((110 * w + 180) * 4) as usize;
    assert_eq!(&frame[inside..inside + 4], &[0, 0, 255, 255]);
    // Wrong-size tile / frame are ignored.
    overlay_pip(&mut frame, w, h, &[1, 2, 3], 10, 10, 60, 40, 12, 3);
    overlay_pip(
        &mut frame,
        w,
        h,
        &pip_tile(60, 40, [0, 0, 255, 255]),
        10,
        10,
        0,
        40,
        12,
        3,
    );
}

#[test]
fn ripple_draws_ring_then_fades() {
    let (w, h) = (320, 200);
    // Fresh press: ring near radius 10 → pixel 10px right of center lit.
    let mut frame = gray_frame(w, h);
    overlay_ripple(&mut frame, w, h, 100.0, 60.0, 0.0);
    let idx = ((60 * w + 110) * 4) as usize;
    let lit = frame[idx] != 0x80 || frame[idx + 1] != 0x80 || frame[idx + 2] != 0x80;
    assert!(lit, "ripple ring not drawn at press instant");
    // Finished (or invalid) progress draws nothing.
    for p in [1.0, 1.5, -0.5] {
        let mut frame = gray_frame(w, h);
        overlay_ripple(&mut frame, w, h, 100.0, 60.0, p);
        assert!(
            frame.iter().all(|&b| b == 0x80),
            "ripple drew at progress {p}"
        );
    }
}

#[test]
fn ripple_expands_over_time() {
    // Count lit pixels early vs late: the ring grows (more circumference
    // pixels) even as it fades.
    let (w, h) = (320, 200);
    let count = |p: f32| {
        let mut frame = gray_frame(w, h);
        overlay_ripple(&mut frame, w, h, 160.0, 100.0, p);
        frame
            .chunks_exact(4)
            .filter(|px| px[0] != 0x80 || px[1] != 0x80 || px[2] != 0x80)
            .count()
    };
    let early = count(0.05);
    let late = count(0.6);
    assert!(early > 0 && late > 0, "ripple missing ({early}, {late})");
    assert!(late > early, "ripple did not expand ({early} → {late})");
}
