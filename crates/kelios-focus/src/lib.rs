//! kelios-focus — pure zoom/focus math for the Kelios recording engine.
//!
//! No platform dependencies: every function takes explicit inputs and
//! returns plain values, so the whole crate is deterministic and
//! unit-testable on any OS backend.

/// 2D vector / point in source pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Add for Vec2 {
    type Output = Vec2;
    fn add(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

/// Easing curves for zoom transitions (config `zoom.curve`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Curve {
    /// Cubic ease-in-out: slow start, fast middle, slow end.
    Cubic,
}

impl Curve {
    /// Maps `t` (clamped to [0, 1]) to eased progress in [0, 1].
    pub fn ease(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Cubic => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }
}

/// Cursor-follow parameters (mirrors `zoom.follow_smoothing` / `dead_zone_px`).
#[derive(Debug, Clone, Copy)]
pub struct FollowParams {
    /// 0.0 = focus locked where the zoom started, 1.0 = glued to the cursor.
    pub smoothing: f32,
    /// Cursor movement within this radius (px) of the focus point is ignored.
    pub dead_zone_px: f32,
}

/// Advances the focus point toward the cursor.
///
/// Movement inside the dead zone is ignored. Just outside it the follow
/// strength eases in across a band twice the dead zone wide, so the focus
/// glides to a stop instead of stuttering between "stopped" and "catching
/// up". Beyond that band the focus approaches the cursor with an exponential
/// lerp whose per-60fps-step factor is `smoothing` (frame-rate independent
/// via `dt_ms`).
pub fn advance_follow(focus: Vec2, cursor: Vec2, params: FollowParams, dt_ms: f32) -> Vec2 {
    let delta = cursor - focus;
    let dist = delta.length();
    if dist <= params.dead_zone_px {
        return focus;
    }
    // Soft knee over [dead_zone, 3*dead_zone]: strength eases from 0 at the
    // dead-zone edge back to full beyond it (smoothstep). With a 0 dead zone
    // the follow is pure exponential.
    let band = params.dead_zone_px.max(0.0) * 2.0;
    let soft = ((dist - params.dead_zone_px) / band).min(1.0);
    let eased = soft * soft * (3.0 - 2.0 * soft);
    let steps = (dt_ms / 1000.0) * 60.0;
    let alpha = 1.0 - (1.0 - params.smoothing.clamp(0.0, 1.0)).powf(steps.max(0.0));
    focus + delta * (alpha * eased)
}

/// Crop rectangle in source pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Computes the source crop rect for `scale` centered on `focus`, clamped to
/// the source bounds. Aspect is preserved; `scale < 1` is treated as 1.
pub fn crop_rect(source_w: f32, source_h: f32, focus: Vec2, scale: f32) -> CropRect {
    let scale = scale.max(1.0);
    let w = (source_w / scale).min(source_w);
    let h = (source_h / scale).min(source_h);
    let x = (focus.x - w * 0.5).clamp(0.0, source_w - w);
    let y = (focus.y - h * 0.5).clamp(0.0, source_h - h);
    CropRect { x, y, w, h }
}

/// Maps a source-space cursor position to output-frame pixels.
///
/// The output frame has the same dimensions as the source (the zoom is a
/// crop + upscale), so the cursor's output position is its offset from the
/// crop origin, scaled by `source / crop`. Returns coordinates that may lie
/// outside `[0, source)` when the cursor is outside the current crop — the
/// caller should skip drawing in that case.
pub fn cursor_output_pos(source_w: f32, source_h: f32, crop: CropRect, cursor: Vec2) -> Vec2 {
    let _ = source_h;
    let sx = source_w / crop.w.max(1.0);
    let sy = source_h / crop.h.max(1.0);
    Vec2::new((cursor.x - crop.x) * sx, (cursor.y - crop.y) * sy)
}

/// PiP placement: fixed corners, or `Auto` (farthest from the focus, so
/// the camera never covers the zoom subject).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PipCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
    Auto,
}

/// Top-left output position of a `pw`×`ph` PiP overlay at a resolved
/// (non-`Auto`) corner, `margin` px from the edges.
pub fn pip_position(
    source_w: f32,
    source_h: f32,
    pw: f32,
    ph: f32,
    margin: f32,
    corner: PipCorner,
) -> (f32, f32) {
    match corner {
        PipCorner::TopLeft => (margin, margin),
        PipCorner::TopRight => (source_w - pw - margin, margin),
        PipCorner::BottomLeft => (margin, source_h - ph - margin),
        PipCorner::BottomRight => (source_w - pw - margin, source_h - ph - margin),
        PipCorner::Auto => (source_w - pw - margin, source_h - ph - margin),
    }
}

/// Resolves which corner a PiP belongs in.
///
/// Fixed corners return themselves. `Auto` keeps `current` until another
/// corner's center is closer to the focus by more than 12% of the screen
/// diagonal — the hysteresis stops the PiP hopping when the focus crosses
/// the middle. `Auto` as `current` (first frame) starts bottom-right.
pub fn resolve_pip_corner(
    source_w: f32,
    source_h: f32,
    focus: Vec2,
    pw: f32,
    ph: f32,
    margin: f32,
    corner: PipCorner,
    current: PipCorner,
) -> PipCorner {
    if corner != PipCorner::Auto {
        return corner;
    }
    let base = if current == PipCorner::Auto {
        PipCorner::BottomRight
    } else {
        current
    };
    let corners = [
        PipCorner::TopLeft,
        PipCorner::TopRight,
        PipCorner::BottomLeft,
        PipCorner::BottomRight,
    ];
    let center = |c: PipCorner| {
        let (x, y) = pip_position(source_w, source_h, pw, ph, margin, c);
        Vec2::new(x + pw * 0.5, y + ph * 0.5)
    };
    let mut best = base;
    let diag = (source_w * source_w + source_h * source_h).sqrt();
    for c in corners {
        let here = (center(c) - focus).length();
        let best_dist = (center(best) - focus).length();
        if here > best_dist + diag * 0.12 {
            best = c;
        }
    }
    best
}

/// Toggle-mode zoom state machine (`zoom.mode = "toggle"`).
///
/// A toggle flips the target between the base scale (1.0) and the active
/// preset. Toggling mid-transition retargets from the currently *displayed*
/// scale, so rapid key mashing stays smooth.
pub struct ZoomState {
    base_scale: f32,
    active_scale: f32,
    from_scale: f32,
    to_scale: f32,
    transition_start_ms: f64,
    transition_duration_ms: f32,
    active: bool,
    curve: Curve,
}

impl ZoomState {
    pub fn new(active_scale: f32, transition_duration_ms: f32, curve: Curve) -> Self {
        Self {
            base_scale: 1.0,
            active_scale,
            from_scale: 1.0,
            to_scale: 1.0,
            transition_start_ms: 0.0,
            transition_duration_ms: transition_duration_ms.max(1.0),
            active: false,
            curve,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn active_scale(&self) -> f32 {
        self.active_scale
    }

    /// Presses the combo: zooms in if idle, zooms out if active.
    pub fn toggle(&mut self, now_ms: f64) {
        let displayed = self.scale_at(now_ms);
        self.active = !self.active;
        self.from_scale = displayed;
        self.to_scale = if self.active {
            self.active_scale
        } else {
            self.base_scale
        };
        self.transition_start_ms = now_ms;
    }

    /// Retargets the zoom to an absolute scale (e.g. a preset's zoom factor
    /// or 1.0 to zoom out). Retargeting mid-transition starts from the
    /// currently displayed scale, so rapid toggles stay continuous.
    pub fn set_target(&mut self, target: f32, now_ms: f64) {
        let displayed = self.scale_at(now_ms);
        self.from_scale = displayed;
        self.to_scale = target.max(self.base_scale);
        self.active = self.to_scale > self.base_scale;
        self.transition_start_ms = now_ms;
    }

    /// The scale currently being transitioned toward.
    pub fn target_scale(&self) -> f32 {
        self.to_scale
    }

    /// The scale currently displayed at time `now_ms`.
    pub fn scale_at(&self, now_ms: f64) -> f32 {
        let elapsed = (now_ms - self.transition_start_ms) as f32;
        let t = elapsed / self.transition_duration_ms;
        self.from_scale + (self.to_scale - self.from_scale) * self.curve.ease(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(a: f32, b: f32, eps: f32) {
        assert!((a - b).abs() < eps, "expected {a} ≈ {b} (±{eps})");
    }

    mod easing {
        use super::*;

        #[test]
        fn endpoints_and_midpoint() {
            for c in [Curve::Cubic] {
                assert_close(c.ease(0.0), 0.0, 1e-6);
                assert_close(c.ease(1.0), 1.0, 1e-6);
                assert_close(c.ease(0.5), 0.5, 1e-6);
            }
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
            let won = resolve_pip_corner(
                1920.0,
                1080.0,
                Vec2::new(100.0, 100.0),
                320.0,
                180.0,
                MARGIN,
                PipCorner::Auto,
                PipCorner::Auto,
            );
            assert_eq!(won, PipCorner::BottomRight);
            let (x, y) = pip_position(1920.0, 1080.0, 320.0, 180.0, MARGIN, won);
            assert_close(x, 1920.0 - 320.0 - MARGIN, 1e-4);
            assert_close(y, 1080.0 - 180.0 - MARGIN, 1e-4);
        }

        #[test]
        fn auto_hysteresis_holds_through_middle() {
            // Focus dead-center: nearest-corner jitter must not move the PiP.
            let first = resolve_pip_corner(
                1920.0,
                1080.0,
                Vec2::new(960.0, 540.0),
                320.0,
                180.0,
                MARGIN,
                PipCorner::Auto,
                PipCorner::Auto,
            );
            let second = resolve_pip_corner(
                1920.0,
                1080.0,
                Vec2::new(1000.0, 560.0),
                320.0,
                180.0,
                MARGIN,
                PipCorner::Auto,
                PipCorner::BottomRight,
            );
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
}
