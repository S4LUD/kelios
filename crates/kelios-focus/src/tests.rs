use super::*;

fn assert_close(a: f32, b: f32, eps: f32) {
    assert!((a - b).abs() < eps, "expected {a} ≈ {b} (±{eps})");
}

mod easing {
    use super::*;

    #[test]
    fn endpoints_and_midpoint() {
        let curve = Curve::Cubic;
        assert_close(curve.ease(0.0), 0.0, 1e-6);
        assert_close(curve.ease(1.0), 1.0, 1e-6);
        assert_close(curve.ease(0.5), 0.5, 1e-6);
    }

    #[test]
    fn monotonic_across_range() {
        let mut prev = -1.0;
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            let v = Curve::Cubic.ease(t);
            assert!(v >= prev, "not monotonic at t={t}: {v} < {prev}");
            prev = v;
        }
    }

    #[test]
    fn clamps_out_of_range() {
        assert_close(Curve::Cubic.ease(-0.5), 0.0, 1e-6);
        assert_close(Curve::Cubic.ease(1.5), 1.0, 1e-6);
    }
}

mod follow {
    use super::*;

    const PARAMS: FollowParams = FollowParams {
        smoothing: 0.6,
        dead_zone_px: 24.0,
    };

    #[test]
    fn dead_zone_ignores_micro_movement() {
        let focus = Vec2::new(500.0, 400.0);
        // 10px jitter is inside the 24px dead zone.
        let next = advance_follow(focus, Vec2::new(510.0, 400.0), PARAMS, 16.0);
        assert_eq!(next, focus);
    }

    #[test]
    fn zero_smoothing_locks_focus() {
        let focus = Vec2::new(500.0, 400.0);
        let params = FollowParams {
            smoothing: 0.0,
            dead_zone_px: 0.0,
        };
        let next = advance_follow(focus, Vec2::new(900.0, 700.0), params, 16.0);
        assert_eq!(next, focus);
    }

    #[test]
    fn full_smoothing_snaps_to_cursor() {
        let focus = Vec2::new(500.0, 400.0);
        let cursor = Vec2::new(900.0, 700.0);
        let params = FollowParams {
            smoothing: 1.0,
            dead_zone_px: 0.0,
        };
        let next = advance_follow(focus, cursor, params, 16.0);
        assert_eq!(next, cursor);
    }

    #[test]
    fn partial_smoothing_moves_toward_cursor_never_past_it() {
        let focus = Vec2::new(500.0, 400.0);
        let cursor = Vec2::new(900.0, 400.0);
        let next = advance_follow(focus, cursor, PARAMS, 16.0);
        assert!(next.x > focus.x && next.x < cursor.x);
    }

    #[test]
    fn follow_strength_ramps_through_soft_band() {
        // Inside the dead zone: no movement. Through the band the step
        // grows smoothly (soft knee) instead of snapping to full speed.
        let focus = Vec2::new(0.0, 0.0);
        let step_at =
            |cursor_x: f32| advance_follow(focus, Vec2::new(cursor_x, 0.0), PARAMS, 16.0).x;
        let inside = step_at(PARAMS.dead_zone_px - 1.0);
        let band_edge = step_at(PARAMS.dead_zone_px + 2.0);
        let mid_band = step_at(PARAMS.dead_zone_px * 3.0);
        let outside = step_at(PARAMS.dead_zone_px * 5.0);
        assert_eq!(inside, 0.0);
        assert!(band_edge > 0.0 && band_edge < mid_band && mid_band < outside);
    }

    #[test]
    fn converges_next_to_cursor_and_settles() {
        let mut focus = Vec2::new(0.0, 0.0);
        let cursor = Vec2::new(400.0, 0.0);
        for _ in 0..2000 {
            focus = advance_follow(focus, cursor, PARAMS, 16.0);
        }
        // The soft knee makes the focus settle just outside the dead
        // zone (within a couple of pixels) instead of crossing it.
        assert!(
            (focus - cursor).length() <= PARAMS.dead_zone_px + 2.0,
            "focus did not settle next to the cursor: {}",
            (focus - cursor).length()
        );
    }

    #[test]
    fn frame_rate_independent_distance_after_1s() {
        // 60 steps of 16.6ms ≈ 1 step of 1000ms for exponential smoothing
        // (dead zone disabled so the comparison is exact).
        let params = FollowParams {
            smoothing: 0.6,
            dead_zone_px: 0.0,
        };
        let a = {
            let mut f = Vec2::new(0.0, 0.0);
            for _ in 0..60 {
                f = advance_follow(f, Vec2::new(1000.0, 0.0), params, 16.667);
            }
            f
        };
        let b = advance_follow(Vec2::new(0.0, 0.0), Vec2::new(1000.0, 0.0), params, 1000.0);
        assert_close(a.x, b.x, 1.0);
    }
}

mod crop {
    use super::*;

    #[test]
    fn half_scale_centers_on_focus() {
        let r = crop_rect(1920.0, 1080.0, Vec2::new(960.0, 540.0), 2.0);
        assert_eq!(
            r,
            CropRect {
                x: 480.0,
                y: 270.0,
                w: 960.0,
                h: 540.0
            }
        );
    }

    #[test]
    fn clamps_to_top_left_corner() {
        let r = crop_rect(1920.0, 1080.0, Vec2::new(0.0, 0.0), 2.0);
        assert_eq!(
            r,
            CropRect {
                x: 0.0,
                y: 0.0,
                w: 960.0,
                h: 540.0
            }
        );
    }

    #[test]
    fn clamps_to_bottom_right_corner() {
        let r = crop_rect(1920.0, 1080.0, Vec2::new(1919.0, 1079.0), 2.0);
        assert_eq!(r.x + r.w, 1920.0);
        assert_eq!(r.y + r.h, 1080.0);
    }

    #[test]
    fn scale_below_one_means_full_frame() {
        let r = crop_rect(1920.0, 1080.0, Vec2::new(960.0, 540.0), 0.5);
        assert_eq!(
            r,
            CropRect {
                x: 0.0,
                y: 0.0,
                w: 1920.0,
                h: 1080.0
            }
        );
    }

    #[test]
    fn off_center_focus_preserves_rect_size() {
        let r = crop_rect(1920.0, 1080.0, Vec2::new(1500.0, 200.0), 2.0);
        assert_close(r.w, 960.0, 1e-4);
        assert_close(r.h, 540.0, 1e-4);
        assert_close(r.x + r.w, 1920.0, 1e-4); // clamped right edge
        assert_eq!(r.y, 0.0); // clamped top edge
    }
}

mod cursor_pos {
    use super::*;

    #[test]
    fn no_zoom_is_identity() {
        let crop = crop_rect(1920.0, 1080.0, Vec2::new(960.0, 540.0), 1.0);
        let p = cursor_output_pos(1920.0, 1080.0, crop, Vec2::new(300.0, 200.0));
        assert_close(p.x, 300.0, 1e-4);
        assert_close(p.y, 200.0, 1e-4);
    }

    #[test]
    fn zoomed_cursor_at_focus_maps_to_center() {
        let focus = Vec2::new(960.0, 540.0);
        let crop = crop_rect(1920.0, 1080.0, focus, 2.5);
        let p = cursor_output_pos(1920.0, 1080.0, crop, focus);
        assert_close(p.x, 960.0, 1e-3);
        assert_close(p.y, 540.0, 1e-3);
    }

    #[test]
    fn zoomed_offset_scales_with_zoom() {
        // Cursor 100px right of focus at 2x → 200px right of center.
        let focus = Vec2::new(960.0, 540.0);
        let crop = crop_rect(1920.0, 1080.0, focus, 2.0);
        let p = cursor_output_pos(1920.0, 1080.0, crop, Vec2::new(1060.0, 540.0));
        assert_close(p.x, 1160.0, 1e-3);
        assert_close(p.y, 540.0, 1e-3);
    }

    #[test]
    fn cursor_outside_crop_maps_outside_output() {
        let crop = crop_rect(1920.0, 1080.0, Vec2::new(480.0, 270.0), 2.0);
        let p = cursor_output_pos(1920.0, 1080.0, crop, Vec2::new(1800.0, 1000.0));
        assert!(
            p.x > 1920.0 || p.y > 1080.0,
            "expected out-of-bounds: {p:?}"
        );
    }
}

mod pip {
    use super::*;

    const MARGIN: f32 = 24.0;

    #[test]
    fn fixed_corners_hug_edges() {
        let (x, y) = pip_position(1920.0, 1080.0, 320.0, 180.0, MARGIN, PipCorner::BottomRight);
        assert_close(x, 1920.0 - 320.0 - MARGIN, 1e-4);
        assert_close(y, 1080.0 - 180.0 - MARGIN, 1e-4);
        let (x, y) = pip_position(1920.0, 1080.0, 320.0, 180.0, MARGIN, PipCorner::TopLeft);
        assert_close(x, MARGIN, 1e-4);
        assert_close(y, MARGIN, 1e-4);
    }

    #[test]
    fn auto_picks_farthest_corner() {
        // Focus top-left → PiP goes bottom-right.
        let won = resolve_pip_corner(PipResolveInput {
            source_size: Vec2::new(1920.0, 1080.0),
            focus: Vec2::new(100.0, 100.0),
            pip_size: Vec2::new(320.0, 180.0),
            margin: MARGIN,
            requested: PipCorner::Auto,
            current: PipCorner::Auto,
        });
        assert_eq!(won, PipCorner::BottomRight);
        let (x, y) = pip_position(1920.0, 1080.0, 320.0, 180.0, MARGIN, won);
        assert_close(x, 1920.0 - 320.0 - MARGIN, 1e-4);
        assert_close(y, 1080.0 - 180.0 - MARGIN, 1e-4);
    }

    #[test]
    fn auto_hysteresis_holds_through_middle() {
        // Focus dead-center: nearest-corner jitter must not move the PiP.
        let first = resolve_pip_corner(PipResolveInput {
            source_size: Vec2::new(1920.0, 1080.0),
            focus: Vec2::new(960.0, 540.0),
            pip_size: Vec2::new(320.0, 180.0),
            margin: MARGIN,
            requested: PipCorner::Auto,
            current: PipCorner::Auto,
        });
        let second = resolve_pip_corner(PipResolveInput {
            source_size: Vec2::new(1920.0, 1080.0),
            focus: Vec2::new(1000.0, 560.0),
            pip_size: Vec2::new(320.0, 180.0),
            margin: MARGIN,
            requested: PipCorner::Auto,
            current: PipCorner::BottomRight,
        });
        assert_eq!(first, PipCorner::BottomRight);
        assert_eq!(first, second);
    }
}

mod state {
    use super::*;

    const DURATION: f32 = 250.0;

    fn state(scale: f32) -> ZoomState {
        ZoomState::new(scale, DURATION, Curve::Cubic)
    }

    #[test]
    fn starts_idle_at_base_scale() {
        let s = state(2.0);
        assert!(!s.is_active());
        assert_close(s.scale_at(0.0), 1.0, 1e-6);
    }

    #[test]
    fn toggle_in_then_out_returns_to_base() {
        let mut s = state(2.0);
        s.toggle(1000.0);
        assert!(s.is_active());
        assert_close(s.scale_at(1000.0 + DURATION as f64), 2.0, 1e-5);
        s.toggle(5000.0);
        assert!(!s.is_active());
        assert_close(s.scale_at(5000.0 + DURATION as f64), 1.0, 1e-5);
    }

    #[test]
    fn transition_progresses_smoothly() {
        let mut s = state(2.0);
        s.toggle(0.0);
        let start = s.scale_at(0.0);
        let mid = s.scale_at(125.0);
        let end = s.scale_at(250.0);
        assert_close(start, 1.0, 1e-6);
        assert!(mid > 1.0 && mid < 2.0, "mid={mid}");
        assert_close(end, 2.0, 1e-5);
    }

    #[test]
    fn mid_transition_toggle_retargets_from_displayed_scale() {
        let mut s = state(2.0);
        s.toggle(0.0);
        let now = 125.0; // halfway in, displayed ≈ 1.5 (cubic midpoint)
        let displayed = s.scale_at(now);
        s.toggle(now);
        // Immediately after the retarget, scale must be continuous.
        assert_close(s.scale_at(now), displayed, 1e-5);
        // And the new target is back at base.
        assert_close(s.scale_at(now + DURATION as f64), 1.0, 1e-5);
    }

    #[test]
    fn scale_stable_after_transition_completes() {
        let mut s = state(2.5);
        s.toggle(0.0);
        assert_close(s.scale_at(10_000.0), 2.5, 1e-5);
        assert_close(s.scale_at(20_000.0), 2.5, 1e-5);
    }

    #[test]
    fn scale_continuous_right_at_toggle_instant() {
        let mut s = state(4.0);
        s.toggle(0.0);
        let before = s.scale_at(249.9);
        s.toggle(249.9);
        let after = s.scale_at(249.9);
        assert_close(before, after, 1e-4);
    }
}
