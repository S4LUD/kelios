use super::*;

pub const AUTO_ZOOM_ALGORITHM_VERSION: u32 = 4;
const MAX_FOCUS_POINTS_PER_SEGMENT: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    CursorMove,
    Click,
    TypingActivity,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorAppearance {
    #[default]
    Arrow,
    Hand,
    Grabbing,
    Pencil,
    IBeam,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractionEvent {
    pub at_ticks: u64,
    pub kind: InteractionKind,
    pub x: u16,
    pub y: u16,
    #[serde(default)]
    pub cursor: CursorAppearance,
}

/// Cursor samples closer than this are part of one continuous movement.
/// Longer gaps represent idle time and hold the previous position instead of
/// making the pointer drift toward the next activity.
pub const MAX_CURSOR_INTERPOLATION_TICKS: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InterpolatedCursor {
    pub x: f64,
    pub y: f64,
    pub cursor: CursorAppearance,
}

pub fn interpolated_cursor_at(
    interactions: &[InteractionEvent],
    at_ticks: u64,
) -> Option<InterpolatedCursor> {
    let insertion = interactions.partition_point(|event| event.at_ticks <= at_ticks);
    let left = interactions[..insertion]
        .iter()
        .rev()
        .find(|event| event.kind == InteractionKind::CursorMove)?;
    let right = interactions[insertion..]
        .iter()
        .find(|event| event.kind == InteractionKind::CursorMove);
    let progress = right
        .filter(|right| {
            right.at_ticks > left.at_ticks
                && right.at_ticks.saturating_sub(left.at_ticks) <= MAX_CURSOR_INTERPOLATION_TICKS
        })
        .map_or(0.0, |right| {
            normalized_progress(at_ticks, left.at_ticks, right.at_ticks)
        });
    let right = right.unwrap_or(left);
    Some(InterpolatedCursor {
        x: (f64::from(left.x) + (f64::from(right.x) - f64::from(left.x)) * progress) / 10_000.0,
        y: (f64::from(left.y) + (f64::from(right.y) - f64::from(left.y)) * progress) / 10_000.0,
        cursor: left.cursor,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoZoomIntensity {
    Subtle,
    Balanced,
    Close,
}

impl AutoZoomIntensity {
    pub const fn scale_milli(self) -> u16 {
        match self {
            Self::Subtle => 1_350,
            Self::Balanced => 1_650,
            Self::Close => 2_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoZoomMotion {
    Smooth,
    Responsive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoZoomSettings {
    pub enabled: bool,
    pub intensity: AutoZoomIntensity,
    pub motion: AutoZoomMotion,
}

impl Default for AutoZoomSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            intensity: AutoZoomIntensity::Balanced,
            motion: AutoZoomMotion::Smooth,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoZoomPlan {
    pub algorithm_version: u32,
    pub settings: AutoZoomSettings,
    pub segments: Vec<AutoZoomSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoZoomSegment {
    pub start_ticks: u64,
    #[serde(default)]
    pub enter_until_ticks: u64,
    pub hold_until_ticks: u64,
    pub end_ticks: u64,
    pub scale_milli: u16,
    /// Retimed base glide; adaptive burst timing is resolved from focus points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus_glide_ticks: Option<u64>,
    pub focus: Vec<AutoZoomFocusPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoZoomFocusPoint {
    pub at_ticks: u64,
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoZoomTransform {
    pub scale: f64,
    pub focus_x: f64,
    pub focus_y: f64,
}

impl Default for AutoZoomTransform {
    fn default() -> Self {
        Self {
            scale: 1.0,
            focus_x: 0.5,
            focus_y: 0.5,
        }
    }
}

impl AutoZoomPlan {
    pub fn generate(
        settings: AutoZoomSettings,
        interactions: &[InteractionEvent],
        duration_ticks: u64,
    ) -> Option<Self> {
        Self::generate_for_speed(settings, interactions, duration_ticks, 1000)
    }

    /// Events are already in the edited clock; all motion windows must use
    /// that same clock rather than retaining one-times source durations.
    pub(crate) fn generate_for_speed(
        settings: AutoZoomSettings,
        interactions: &[InteractionEvent],
        duration_ticks: u64,
        speed_milli: u16,
    ) -> Option<Self> {
        if !settings.enabled || duration_ticks == 0 {
            return None;
        }
        let triggers = interactions
            .iter()
            .copied()
            .filter(|event| {
                matches!(
                    event.kind,
                    InteractionKind::Click | InteractionKind::TypingActivity
                ) && event.at_ticks < duration_ticks
            })
            .collect::<Vec<_>>();
        if triggers.is_empty() {
            return None;
        }

        let clock = |ticks: u64| -> u64 {
            let speed = u128::from(speed_milli.max(1));
            ((u128::from(ticks) * 1000 + speed / 2) / speed)
                .min(u128::from(u64::MAX))
                .max(1) as u64
        };
        let activity_delay = clock(settings.motion.activity_delay_ticks());
        let enter_duration = clock(settings.motion.enter_duration_ticks());
        let hold = clock(match settings.motion {
            AutoZoomMotion::Smooth => 650_000,
            AutoZoomMotion::Responsive => 450_000,
        });
        let minimum_dwell = clock(match settings.motion {
            AutoZoomMotion::Smooth => 300_000,
            AutoZoomMotion::Responsive => 180_000,
        });
        let exit = clock(settings.motion.exit_duration_ticks());
        let merge_gap = clock(250_000);
        let mut segments: Vec<AutoZoomSegment> = Vec::new();

        for trigger in triggers {
            let focus_at = trigger
                .at_ticks
                .saturating_add(activity_delay)
                .min(duration_ticks);
            if let Some(previous) = segments.last_mut()
                && focus_at <= previous.end_ticks.saturating_add(merge_gap)
            {
                previous.hold_until_ticks = trigger
                    .at_ticks
                    .saturating_add(hold)
                    .min(duration_ticks)
                    .max(
                        previous
                            .enter_until_ticks
                            .saturating_add(minimum_dwell)
                            .min(duration_ticks),
                    );
                previous.end_ticks = previous
                    .hold_until_ticks
                    .saturating_add(exit)
                    .min(duration_ticks);
                let point = AutoZoomFocusPoint {
                    at_ticks: focus_at.min(previous.hold_until_ticks),
                    x: trigger.x,
                    y: trigger.y,
                };
                if let Some(last) = previous.focus.last_mut()
                    && last.at_ticks == point.at_ticks
                {
                    *last = point;
                    continue;
                }
                if previous
                    .focus
                    .last()
                    // Keep nearby controls in one stable frame instead of
                    // chasing every small click or typing-position change.
                    .is_none_or(|last| focus_distance(*last, point) >= stable_focus_radius(previous.scale_milli))
                {
                    if previous.focus.len() >= MAX_FOCUS_POINTS_PER_SEGMENT {
                        previous
                            .focus
                            .remove(previous.focus.len().saturating_sub(2));
                    }
                    previous.focus.push(point);
                }
                continue;
            }
            let start_ticks = focus_at;
            let enter_until_ticks = start_ticks
                .saturating_add(enter_duration)
                .min(duration_ticks);
            let hold_until_ticks = trigger
                .at_ticks
                .saturating_add(hold)
                .min(duration_ticks)
                .max(
                    enter_until_ticks
                        .saturating_add(minimum_dwell)
                        .min(duration_ticks),
                );
            let end_ticks = hold_until_ticks.saturating_add(exit).min(duration_ticks);
            segments.push(AutoZoomSegment {
                start_ticks,
                enter_until_ticks,
                hold_until_ticks,
                end_ticks,
                scale_milli: settings.intensity.scale_milli(),
                focus_glide_ticks: (speed_milli != 1000)
                    .then(|| clock(settings.motion.focus_glide_ticks())),
                focus: vec![AutoZoomFocusPoint {
                    at_ticks: start_ticks,
                    x: trigger.x,
                    y: trigger.y,
                }],
            });
        }

        Some(Self {
            algorithm_version: AUTO_ZOOM_ALGORITHM_VERSION,
            settings,
            segments,
        })
    }

    pub fn transform_at(&self, at_ticks: u64) -> AutoZoomTransform {
        let Some(segment) = self
            .segments
            .iter()
            .find(|segment| at_ticks >= segment.start_ticks && at_ticks <= segment.end_ticks)
        else {
            return AutoZoomTransform::default();
        };
        let target_scale = f64::from(segment.scale_milli) / 1_000.0;
        let eased = if at_ticks < segment.enter_until_ticks {
            motion_easing(
                normalized_progress(at_ticks, segment.start_ticks, segment.enter_until_ticks),
                self.settings.motion,
            )
        } else if at_ticks > segment.hold_until_ticks {
            1.0 - motion_easing(
                normalized_progress(at_ticks, segment.hold_until_ticks, segment.end_ticks),
                self.settings.motion,
            )
        } else {
            1.0
        };
        let (focus_x, focus_y) = interpolated_focus(
            &segment.focus,
            at_ticks,
            self.settings.motion,
            segment
                .focus_glide_ticks
                .unwrap_or_else(|| self.settings.motion.focus_glide_ticks()),
        );
        AutoZoomTransform {
            scale: 1.0 + (target_scale - 1.0) * eased,
            focus_x,
            focus_y,
        }
    }
}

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

fn focus_distance(left: AutoZoomFocusPoint, right: AutoZoomFocusPoint) -> u16 {
    left.x.abs_diff(right.x).max(left.y.abs_diff(right.y))
}

fn stable_focus_radius(scale_milli: u16) -> u16 {
    // About 12% of the visible source extent; tighter crops have less room.
    (1_200_000 / u32::from(scale_milli.max(1000))) as u16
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
        let progress = motion_easing(normalized_progress(at_ticks, self.start_ticks,
            self.start_ticks.saturating_add(self.duration_ticks)), motion);
        (self.from_x + (self.to_x - self.from_x) * progress,
         self.from_y + (self.to_y - self.from_y) * progress)
    }
}

pub fn auto_zoom_focus_transitions(
    points: &[AutoZoomFocusPoint], motion: AutoZoomMotion, glide_ticks: u64,
) -> impl Iterator<Item = AutoZoomFocusTransition> + '_ {
    points.iter().scan(None::<AutoZoomFocusTransition>, move |state, point| {
        let target = (f64::from(point.x) / 10_000.0, f64::from(point.y) / 10_000.0);
        let Some(previous) = *state else {
            let first = AutoZoomFocusTransition { start_ticks: point.at_ticks, duration_ticks: 1,
                from_x: target.0, from_y: target.1, to_x: target.0, to_y: target.1 };
            *state = Some(first);
            return Some(first);
        };
        let (from_x, from_y) = previous.position_at(point.at_ticks, motion);
        // Bursts shorten the glide proportionally to their spacing, without
        // imposing unretimed millisecond constants on edited-speed timelines.
        let spacing = point.at_ticks.saturating_sub(previous.start_ticks);
        let duration_ticks = spacing.saturating_mul(3).saturating_div(5)
            .clamp((glide_ticks / 4).max(1), glide_ticks.max(1));
        let next = AutoZoomFocusTransition {
            start_ticks: point.at_ticks, duration_ticks, from_x, from_y,
            to_x: target.0, to_y: target.1,
        };
        *state = Some(next);
        Some(next)
    })
}

fn normalized_progress(value: u64, start: u64, end: u64) -> f64 {
    if end <= start {
        return 1.0;
    }
    (value.saturating_sub(start) as f64 / (end - start) as f64).clamp(0.0, 1.0)
}

fn motion_easing(progress: f64, motion: AutoZoomMotion) -> f64 {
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

fn interpolated_focus(
    points: &[AutoZoomFocusPoint],
    at_ticks: u64,
    motion: AutoZoomMotion,
    glide_ticks: u64,
) -> (f64, f64) {
    let active = points.partition_point(|point| point.at_ticks <= at_ticks).max(1).min(points.len());
    auto_zoom_focus_transitions(&points[..active], motion, glide_ticks)
        .last().map_or((0.5, 0.5), |transition| transition.position_at(at_ticks, motion))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_retargets_from_displayed_position_without_jumps() {
        let points = [
            AutoZoomFocusPoint { at_ticks: 0, x: 1000, y: 9000 },
            AutoZoomFocusPoint { at_ticks: 500_000, x: 9000, y: 1000 },
            AutoZoomFocusPoint { at_ticks: 600_000, x: 2000, y: 8000 },
            AutoZoomFocusPoint { at_ticks: 640_000, x: 8000, y: 2000 },
        ];
        for motion in [AutoZoomMotion::Smooth, AutoZoomMotion::Responsive] {
            let transitions: Vec<_> = auto_zoom_focus_transitions(&points, motion, motion.focus_glide_ticks()).collect();
            for pair in transitions.windows(2) {
                let at = pair[1].start_ticks;
                assert_eq!(pair[0].position_at(at, motion), pair[1].position_at(at, motion));
                let before = interpolated_focus(&points, at - 1, motion, motion.focus_glide_ticks());
                let after = interpolated_focus(&points, at, motion, motion.focus_glide_ticks());
                assert!((before.0 - after.0).abs() < 0.0001);
                assert!((before.1 - after.1).abs() < 0.0001);
            }
            assert!(transitions[2].duration_ticks < transitions[1].duration_ticks);
            assert_eq!(interpolated_focus(&points, 1_000_000, motion, motion.focus_glide_ticks()), (0.8, 0.2));
        }
    }

    #[test]
    fn nearby_activity_holds_framing_but_distant_click_retargets() {
        let events: Vec<_> = [(1_000_000, 3000, 4000), (1_200_000, 3200, 4200),
            (1_400_000, 3400, 4400), (1_600_000, 9000, 9000)].into_iter()
            .map(|(at_ticks, x, y)| InteractionEvent { at_ticks, x, y,
                kind: InteractionKind::Click, cursor: CursorAppearance::Arrow }).collect();
        let plan = AutoZoomPlan::generate(AutoZoomSettings::default(), &events, 4_000_000).unwrap();
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.segments[0].focus.len(), 2);
        assert_eq!(plan.transform_at(1_500_000).focus_x, 0.3);
        assert!(plan.transform_at(2_000_000).focus_x > 0.8);
    }

    #[test]
    fn burst_motion_is_source_clock_equivalent_at_every_speed() {
        let original = [AutoZoomFocusPoint { at_ticks: 100_000, x: 0, y: 10_000 },
            AutoZoomFocusPoint { at_ticks: 700_000, x: 10_000, y: 0 },
            AutoZoomFocusPoint { at_ticks: 790_000, x: 2000, y: 8000 }];
        for speed in [250u64, 500, 1000, 2000, 3000] {
            let retime = |t: u64| (t * 1000 + speed / 2) / speed;
            let points: Vec<_> = original.iter().map(|p| AutoZoomFocusPoint { at_ticks: retime(p.at_ticks), ..*p }).collect();
            for motion in [AutoZoomMotion::Smooth, AutoZoomMotion::Responsive] {
                for time in (100_000..1_200_000).step_by(13_000) {
                    let source = interpolated_focus(&original, time, motion, motion.focus_glide_ticks());
                    let edited = interpolated_focus(&points, retime(time), motion, retime(motion.focus_glide_ticks()));
                    assert!((source.0 - edited.0).abs() < 0.0001);
                    assert!((source.1 - edited.1).abs() < 0.0001);
                    assert!((0.0..=1.0).contains(&edited.0));
                    assert!((0.0..=1.0).contains(&edited.1));
                }
            }
        }
    }

    #[test]
    fn cursor_interpolates_motion_but_holds_across_idle_time() {
        let interactions = [
            InteractionEvent {
                at_ticks: 100_000,
                kind: InteractionKind::CursorMove,
                x: 1_000,
                y: 2_000,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 150_000,
                kind: InteractionKind::CursorMove,
                x: 3_000,
                y: 4_000,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 500_000,
                kind: InteractionKind::CursorMove,
                x: 9_000,
                y: 8_000,
                cursor: CursorAppearance::Hand,
            },
        ];

        let moving = interpolated_cursor_at(&interactions, 125_000).unwrap();
        assert!((moving.x - 0.2).abs() < f64::EPSILON);
        assert!((moving.y - 0.3).abs() < f64::EPSILON);
        let idle = interpolated_cursor_at(&interactions, 300_000).unwrap();
        assert!((idle.x - 0.3).abs() < f64::EPSILON);
        assert!((idle.y - 0.4).abs() < f64::EPSILON);
        assert_eq!(idle.cursor, CursorAppearance::Arrow);
    }

    #[test]
    fn smooth_zoom_easing_has_stationary_endpoints() {
        let epsilon = 0.000_001;
        let start_velocity = motion_easing(epsilon, AutoZoomMotion::Smooth) / epsilon;
        let end_velocity = (1.0 - motion_easing(1.0 - epsilon, AutoZoomMotion::Smooth)) / epsilon;
        assert!(start_velocity < 0.001);
        assert!(end_velocity < 0.001);
        assert_eq!(motion_easing(0.0, AutoZoomMotion::Smooth), 0.0);
        assert_eq!(motion_easing(1.0, AutoZoomMotion::Smooth), 1.0);
    }

    #[test]
    fn generates_and_evaluates_a_non_destructive_click_zoom() {
        let interactions = [
            InteractionEvent {
                at_ticks: 900_000,
                kind: InteractionKind::CursorMove,
                x: 2_000,
                y: 3_000,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 1_000_000,
                kind: InteractionKind::Click,
                x: 2_500,
                y: 3_500,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 1_300_000,
                kind: InteractionKind::CursorMove,
                x: 4_000,
                y: 5_000,
                cursor: CursorAppearance::Arrow,
            },
        ];
        let plan = AutoZoomPlan::generate(AutoZoomSettings::default(), &interactions, 4_000_000)
            .expect("click should create a plan");
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.transform_at(1_020_000), AutoZoomTransform::default());
        let entering = plan.transform_at(1_300_000);
        assert!(entering.scale > 1.0 && entering.scale < 1.65);
        let active = plan.transform_at(1_700_000);
        assert!((active.scale - 1.65).abs() < 0.01);
        assert!((active.focus_x - 0.25).abs() < 0.01);
        assert!((active.focus_y - 0.35).abs() < 0.01);
        assert_eq!(plan.transform_at(4_000_000), AutoZoomTransform::default());
    }

    #[test]
    fn smooth_zoom_reaches_and_leaves_focus_without_a_long_lag() {
        let click = InteractionEvent {
            at_ticks: 1_000_000,
            kind: InteractionKind::Click,
            x: 2_500,
            y: 3_500,
            cursor: CursorAppearance::Arrow,
        };
        let plan = AutoZoomPlan::generate(AutoZoomSettings::default(), &[click], 4_000_000)
            .expect("click should create a plan");
        assert!(plan.transform_at(1_600_000).scale > 1.5);
        assert!((plan.transform_at(2_720_000).scale - 1.0).abs() < 0.001);
    }

    #[test]
    fn nearby_clicks_merge_into_one_continuous_move() {
        let events = [
            InteractionEvent {
                at_ticks: 1_000_000,
                kind: InteractionKind::Click,
                x: 2_000,
                y: 2_000,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 2_000_000,
                kind: InteractionKind::Click,
                x: 8_000,
                y: 8_000,
                cursor: CursorAppearance::Arrow,
            },
        ];
        let plan = AutoZoomPlan::generate(AutoZoomSettings::default(), &events, 5_000_000).unwrap();
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.segments[0].focus.len(), 2);
    }

    #[test]
    fn typing_activity_extends_zoom_without_storing_keys_or_redundant_focus_points() {
        let events = [
            InteractionEvent {
                at_ticks: 1_000_000,
                kind: InteractionKind::Click,
                x: 3_000,
                y: 4_000,
                cursor: CursorAppearance::IBeam,
            },
            InteractionEvent {
                at_ticks: 2_000_000,
                kind: InteractionKind::TypingActivity,
                x: 3_000,
                y: 4_000,
                cursor: CursorAppearance::IBeam,
            },
        ];
        let plan = AutoZoomPlan::generate(AutoZoomSettings::default(), &events, 5_000_000).unwrap();
        assert_eq!(plan.segments.len(), 1);
        assert_eq!(plan.segments[0].focus.len(), 1);
        assert_eq!(plan.segments[0].hold_until_ticks, 2_650_000);
    }

    #[test]
    fn decode_regenerates_an_outdated_plan_from_interactions() {
        let mut project = ProjectManifest::new("auto-zoom-migration", 4.0, 60);
        project.interactions = vec![
            InteractionEvent {
                at_ticks: 700_000,
                kind: InteractionKind::CursorMove,
                x: 1_000,
                y: 1_000,
                cursor: CursorAppearance::Arrow,
            },
            InteractionEvent {
                at_ticks: 1_000_000,
                kind: InteractionKind::Click,
                x: 8_000,
                y: 7_000,
                cursor: CursorAppearance::Arrow,
            },
        ];
        project.auto_zoom = AutoZoomPlan::generate(
            AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        project.pointer_overlay = true;
        project.auto_zoom.as_mut().unwrap().algorithm_version = 1;

        let encoded = serde_json::to_vec(&project).unwrap();
        let migrated = decode_manifest(&encoded, "unused").unwrap();
        assert!(migrated.baked_cursor);
        let plan = migrated.auto_zoom.unwrap();

        assert_eq!(plan.algorithm_version, AUTO_ZOOM_ALGORITHM_VERSION);
        assert_eq!(plan.segments[0].focus.len(), 1);
        assert_eq!(plan.segments[0].focus[0].x, 8_000);
    }

    #[test]
    fn updating_version_two_and_three_zoom_preserves_sources_and_cursor_rendering() {
        let mut project = ProjectManifest::new("auto-zoom-timing-migration", 4.0, 60);
        project.interactions.push(InteractionEvent {
            at_ticks: 1_000_000,
            kind: InteractionKind::Click,
            x: 8_000,
            y: 7_000,
            cursor: CursorAppearance::Arrow,
        });
        project.auto_zoom = AutoZoomPlan::generate(
            AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        project.pointer_overlay = true;
        project.baked_cursor = false;
        for version in [2, 3] {
            project.auto_zoom.as_mut().unwrap().algorithm_version = version;
            let encoded = serde_json::to_vec(&project).unwrap();
            let migrated = decode_manifest(&encoded, "unused").unwrap();
            assert!(!migrated.baked_cursor);
            assert_eq!(migrated.interactions, project.interactions);
            assert_eq!(migrated.assets, project.assets);
            assert_eq!(migrated.tracks, project.tracks);
            let plan = migrated.auto_zoom.unwrap();
            assert_eq!(plan.algorithm_version, AUTO_ZOOM_ALGORITHM_VERSION);
            assert!(plan.transform_at(1_600_000).scale > 1.5);
        }
    }
}
