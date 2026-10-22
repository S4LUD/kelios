use super::*;

fn gray_frame(w: u32, h: u32) -> Vec<u8> {
    vec![0x80; (w * h * 4) as usize]
}

fn changed_pixels(frame: &[u8]) -> usize {
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel != [0x80, 0x80, 0x80, 0x80])
        .count()
}

#[test]
fn cursor_size_setting_changes_area_and_preserves_hotspot_alignment() {
    let (w, h) = (320, 240);
    for kind in [CursorKind::Arrow, CursorKind::Hand, CursorKind::IBeam, CursorKind::Pencil] {
        let sprite = cursor_sprite(kind).unwrap();
        let mut areas = Vec::new();
        for percent in [50, 100, 200] {
            let mut frame = gray_frame(w, h);
            overlay_cursor(&mut frame, w, h, 100.0, 100.0, 1.0, 1.0, kind, percent);
            areas.push(changed_pixels(&frame));
            let scale = kelios_project::cursor_size_scale(percent) as f32;
            let left = 100.0 - sprite.hotspot.0 * scale;
            let top = 100.0 - sprite.hotspot.1 * scale;
            for y in 0..h {
                for x in 0..w {
                    let index = ((y * w + x) * 4) as usize;
                    if frame[index..index + 4] != [0x80; 4] {
                        assert!(x as f32 >= left.floor() && (x as f32) < (left + 32.0 * scale).ceil());
                        assert!(y as f32 >= top.floor() && (y as f32) < (top + 32.0 * scale).ceil());
                    }
                }
            }
        }
        assert!(areas[0] > 0 && areas[0] < areas[1] && areas[1] < areas[2]);
    }
}

#[test]
fn every_visible_cursor_sprite_draws() {
    let (w, h) = (320, 200);
    for kind in [
        CursorKind::Arrow,
        CursorKind::Hand,
        CursorKind::Grabbing,
        CursorKind::IBeam,
        CursorKind::Pencil,
    ] {
        let mut frame = gray_frame(w, h);
        overlay_cursor(&mut frame, w, h, 100.0, 60.0, 1.0, 1.0, kind, 100);
        assert!(changed_pixels(&frame) > 0, "{kind:?} cursor not drawn");
    }
}

#[test]
fn every_cursor_sprite_has_light_detail_and_a_dark_edge() {
    for (name, sprite) in [
        ("arrow", CURSOR_ARROW),
        ("hand", CURSOR_HAND),
        ("grabbing", CURSOR_GRABBING),
        ("ibeam", CURSOR_IBEAM),
        ("pencil", CURSOR_PENCIL),
    ] {
        let mut light_pixels = 0;
        let mut dark_pixels = 0;

        for pixel in sprite.as_chunks::<4>().0 {
            if pixel[3] < 192 {
                continue;
            }
            if pixel[..3].iter().all(|channel| *channel >= 180) {
                light_pixels += 1;
            }
            if pixel[..3].iter().all(|channel| *channel <= 64) {
                dark_pixels += 1;
            }
        }

        assert!(light_pixels > 0, "{name} cursor has no light detail");
        assert!(dark_pixels > 0, "{name} cursor has no dark edge");
    }
}

#[test]
fn hidden_draws_nothing() {
    let (w, h) = (320, 200);
    let mut frame = gray_frame(w, h);
    overlay_cursor(&mut frame, w, h, 100.0, 60.0, 4.0, 1.0, CursorKind::Hidden, 100);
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
            100,
        );
        changed_pixels(&frame)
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
            100,
        );
        changed_pixels(&frame)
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
    overlay_cursor(&mut frame, w, h, -500.0, -500.0, 4.0, 1.0, CursorKind::Hand, 100);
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
        100,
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
        100,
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
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] != 0x80 || px[1] != 0x80 || px[2] != 0x80)
            .count()
    };
    let early = count(0.05);
    let late = count(0.6);
    assert!(early > 0 && late > 0, "ripple missing ({early}, {late})");
    assert!(late > early, "ripple did not expand ({early} → {late})");
}

#[test]
fn transparent_pip_preserves_background_and_blends_soft_edges(){
    let mut frame=[100,120,140,255].repeat(12*12);let before=frame.clone();let mut pip=vec![0;8*8*4];
    pip[(4*8+4)*4..][..4].copy_from_slice(&[0,0,240,128]);
    overlay_pip(&mut frame,12,12,&pip,2,2,8,8,0,0);
    assert_eq!(&frame[..4],&before[..4]);assert_eq!(&frame[(3*12+3)*4..][..4],&[100,120,140,255]);
    let p=&frame[(6*12+6)*4..][..4];assert_eq!(p,&[49,59,190,255]);
}
