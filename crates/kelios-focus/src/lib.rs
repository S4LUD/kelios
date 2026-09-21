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
#[derive(Debug, Clone, Copy)]
pub struct PipResolveInput {
    pub source_size: Vec2,
    pub focus: Vec2,
    pub pip_size: Vec2,
    pub margin: f32,
    pub requested: PipCorner,
    pub current: PipCorner,
}

pub fn resolve_pip_corner(input: PipResolveInput) -> PipCorner {
    let PipResolveInput {
        source_size,
        focus,
        pip_size,
        margin,
        requested,
        current,
    } = input;
    let (source_w, source_h) = (source_size.x, source_size.y);
    let (pw, ph) = (pip_size.x, pip_size.y);
    if requested != PipCorner::Auto {
        return requested;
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
mod tests;
