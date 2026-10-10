use super::*;

pub const AUTO_ZOOM_ALGORITHM_VERSION: u32 = 3;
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
    /// Retimed focus glide; absent in legacy and one-times source plans.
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
                    .is_none_or(|last| focus_distance(*last, point) >= 100)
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
            Self::Smooth => 100_000,
            Self::Responsive => 80_000,
        }
    }

    pub const fn enter_duration_ticks(self) -> u64 {
        match self {
            Self::Smooth => 680_000,
            Self::Responsive => 450_000,
        }
    }

    pub const fn exit_duration_ticks(self) -> u64 {
        match self {
            Self::Smooth => 640_000,
            Self::Responsive => 400_000,
        }
    }

    pub const fn focus_glide_ticks(self) -> u64 {
        match self {
            Self::Smooth => 600_000,
            Self::Responsive => 380_000,
        }
    }
}

fn focus_distance(left: AutoZoomFocusPoint, right: AutoZoomFocusPoint) -> u16 {
    left.x.abs_diff(right.x).max(left.y.abs_diff(right.y))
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
    if points.is_empty() {
        return (0.5, 0.5);
    }
    let active_index = points
        .partition_point(|point| point.at_ticks <= at_ticks)
        .saturating_sub(1);
    let right = &points[active_index];
    let left = active_index
        .checked_sub(1)
        .and_then(|index| points.get(index))
        .unwrap_or(right);
    let progress = motion_easing(
        normalized_progress(
            at_ticks,
            right.at_ticks,
            right.at_ticks.saturating_add(glide_ticks),
        ),
        motion,
    );
    let x = f64::from(left.x) + (f64::from(right.x) - f64::from(left.x)) * progress;
    let y = f64::from(left.y) + (f64::from(right.y) - f64::from(left.y)) * progress;
    (x / 10_000.0, y / 10_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(plan.transform_at(1_050_000), AutoZoomTransform::default());
        let entering = plan.transform_at(1_300_000);
        assert!(entering.scale > 1.0 && entering.scale < 1.65);
        let active = plan.transform_at(2_000_000);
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
    fn updating_version_two_zoom_preserves_separate_cursor_rendering() {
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
        project.auto_zoom.as_mut().unwrap().algorithm_version = 2;

        let encoded = serde_json::to_vec(&project).unwrap();
        let migrated = decode_manifest(&encoded, "unused").unwrap();
        assert!(!migrated.baked_cursor);
        let plan = migrated.auto_zoom.unwrap();
        assert_eq!(plan.algorithm_version, AUTO_ZOOM_ALGORITHM_VERSION);
        assert!(plan.transform_at(1_600_000).scale > 1.5);
    }
}
