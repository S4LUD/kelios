use super::*;

impl AutoZoomMotion {
    pub const fn activity_delay_ticks(self) -> u64 {
        match self {
            Self::Smooth => 40_000,
            Self::Responsive => 20_000,
        }
    }

    pub const fn enter_duration_ticks(self) -> u64 {
        match self {
            Self::Smooth => 450_000,
            Self::Responsive => 300_000,
        }
    }

    pub const fn exit_duration_ticks(self) -> u64 {
        match self {
            Self::Smooth => 460_000,
            Self::Responsive => 300_000,
        }
    }

    pub const fn focus_glide_ticks(self) -> u64 {
        match self {
            Self::Smooth => 320_000,
            Self::Responsive => 200_000,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AutoZoomFramingTransition {
    pub start_ticks: u64,
    pub duration_ticks: u64,
    pub from: AutoZoomTransform,
    pub to: AutoZoomTransform,
}

impl AutoZoomFramingTransition {
    pub fn transform_at(self, at: u64, motion: AutoZoomMotion) -> AutoZoomTransform {
        if at >= self.start_ticks.saturating_add(self.duration_ticks) {
            return self.to;
        }
        let p = motion_easing(
            normalized_progress(
                at,
                self.start_ticks,
                self.start_ticks.saturating_add(self.duration_ticks),
            ),
            motion,
        );
        AutoZoomTransform {
            scale: self.from.scale + (self.to.scale - self.from.scale) * p,
            focus_x: self.from.focus_x + (self.to.focus_x - self.from.focus_x) * p,
            focus_y: self.from.focus_y + (self.to.focus_y - self.from.focus_y) * p,
        }
    }
}

pub fn auto_zoom_framing_transitions(
    points: &[AutoZoomFramingPoint],
    motion: AutoZoomMotion,
) -> impl Iterator<Item = AutoZoomFramingTransition> + '_ {
    points
        .iter()
        .scan(None::<AutoZoomFramingTransition>, move |state, point| {
            let to = AutoZoomTransform {
                scale: f64::from(point.scale_milli) / 1000.0,
                focus_x: f64::from(point.x) / 10_000.0,
                focus_y: f64::from(point.y) / 10_000.0,
            };
            let from = state.map_or(to, |last| last.transform_at(point.at_ticks, motion));
            let duration_ticks = state.map_or(1, |last| {
                (point
                    .at_ticks
                    .saturating_sub(last.start_ticks)
                    .saturating_mul(3)
                    / 5)
                .clamp((point.glide_ticks / 4).max(1), point.glide_ticks.max(1))
            });
            let next = AutoZoomFramingTransition {
                start_ticks: point.at_ticks,
                duration_ticks,
                from,
                to,
            };
            *state = Some(next);
            Some(next)
        })
}

/// A resolved pan shared by preview and export. Coordinates remain floating
/// point so retargeting does not introduce quantization jumps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoZoomFocusTransition {
    pub start_ticks: u64,
    pub duration_ticks: u64,
    pub from_x: f64,
    pub from_y: f64,
    pub to_x: f64,
    pub to_y: f64,
}

impl AutoZoomFocusTransition {
    pub fn position_at(self, at_ticks: u64, motion: AutoZoomMotion) -> (f64, f64) {
        if at_ticks >= self.start_ticks.saturating_add(self.duration_ticks) {
            return (self.to_x, self.to_y);
        }
        let progress = motion_easing(
            normalized_progress(
                at_ticks,
                self.start_ticks,
                self.start_ticks.saturating_add(self.duration_ticks),
            ),
            motion,
        );
        (
            self.from_x + (self.to_x - self.from_x) * progress,
            self.from_y + (self.to_y - self.from_y) * progress,
        )
    }
}

pub fn auto_zoom_focus_transitions(
    points: &[AutoZoomFocusPoint],
    motion: AutoZoomMotion,
    glide_ticks: u64,
) -> impl Iterator<Item = AutoZoomFocusTransition> + '_ {
    points
        .iter()
        .scan(None::<AutoZoomFocusTransition>, move |state, point| {
            let target = (f64::from(point.x) / 10_000.0, f64::from(point.y) / 10_000.0);
            let Some(previous) = *state else {
                let first = AutoZoomFocusTransition {
                    start_ticks: point.at_ticks,
                    duration_ticks: 1,
                    from_x: target.0,
                    from_y: target.1,
                    to_x: target.0,
                    to_y: target.1,
                };
                *state = Some(first);
                return Some(first);
            };
            let (from_x, from_y) = previous.position_at(point.at_ticks, motion);
            // Bursts shorten the glide proportionally to their spacing, without
            // imposing unretimed millisecond constants on edited-speed timelines.
            let spacing = point.at_ticks.saturating_sub(previous.start_ticks);
            let duration_ticks = spacing
                .saturating_mul(3)
                .saturating_div(5)
                .clamp((glide_ticks / 4).max(1), glide_ticks.max(1));
            let next = AutoZoomFocusTransition {
                start_ticks: point.at_ticks,
                duration_ticks,
                from_x,
                from_y,
                to_x: target.0,
                to_y: target.1,
            };
            *state = Some(next);
            Some(next)
        })
}

pub(super) fn normalized_progress(value: u64, start: u64, end: u64) -> f64 {
    if end <= start {
        return 1.0;
    }
    (value.saturating_sub(start) as f64 / (end - start) as f64).clamp(0.0, 1.0)
}

pub(super) fn motion_easing(progress: f64, motion: AutoZoomMotion) -> f64 {
    let progress = progress.clamp(0.0, 1.0);
    match motion {
        // Smoothstep reaches both endpoints with zero velocity, avoiding the
        // visible snap produced by truncating a spring response at t=1.
        AutoZoomMotion::Smooth => progress * progress * (3.0 - 2.0 * progress),
        AutoZoomMotion::Responsive => {
            let omega = 9.0;
            let response = 1.0 - (1.0 + omega * progress) * (-omega * progress).exp();
            let end = 1.0 - (1.0 + omega) * (-omega).exp();
            (response / end).clamp(0.0, 1.0)
        }
    }
}

pub(super) fn interpolated_focus(
    points: &[AutoZoomFocusPoint],
    at_ticks: u64,
    motion: AutoZoomMotion,
    glide_ticks: u64,
) -> (f64, f64) {
    let active = points
        .partition_point(|point| point.at_ticks <= at_ticks)
        .max(1)
        .min(points.len());
    auto_zoom_focus_transitions(&points[..active], motion, glide_ticks)
        .last()
        .map_or((0.5, 0.5), |transition| {
            transition.position_at(at_ticks, motion)
        })
}
