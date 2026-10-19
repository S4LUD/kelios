//! Estimate only repaired same-line caret gaps with continuing typing evidence.
//! Never interpolate mouse motion, uncorrupted metadata, wraps, clicks or idle.
use super::*;

fn caret_at(
    events: &[InteractionEvent],
    at: u64,
    repair: &caret_repair::AnchorRepair,
) -> Option<InteractionEvent> {
    let first = events.partition_point(|event| event.at_ticks < at);
    events[first..]
        .iter()
        .take_while(|event| event.at_ticks == at)
        .filter(|event| event.kind == InteractionKind::CaretActivity && repair.accepts(**event))
        .last()
        .copied()
}

fn continuous_activity(events: &[InteractionEvent], from: u64, tps: u64) -> bool {
    let mut last = from;
    for event in events {
        if matches!(
            event.kind,
            InteractionKind::Click | InteractionKind::PointerDown
        ) {
            return false;
        }
        if matches!(
            event.kind,
            InteractionKind::CaretActivity | InteractionKind::TypingActivity
        ) {
            if event.at_ticks.saturating_sub(last) > tps * 4 / 5 {
                return false;
            }
            last = event.at_ticks;
        }
    }
    true
}

pub(super) fn apply(
    plan: &mut CanvasFollowPlan,
    events: &[InteractionEvent],
    repair: &caret_repair::AnchorRepair,
    tps: u64,
) {
    for pair in plan.points.windows(2) {
        let [left, right] = [pair[0], pair[1]];
        if left.target == right.target {
            continue;
        }
        let (Some(a), Some(b)) = (
            caret_at(events, left.at_ticks, repair),
            caret_at(events, right.at_ticks, repair),
        ) else {
            continue;
        };
        if a.y.abs_diff(b.y) > 8 || a.x.abs_diff(b.x) <= 8 {
            continue;
        }
        let direction = (i32::from(b.x) - i32::from(a.x)).signum();
        let start = events.partition_point(|event| event.at_ticks <= a.at_ticks);
        let end = events.partition_point(|event| event.at_ticks <= b.at_ticks);
        // Do not anticipate a reversal. Begin estimating in the new direction
        // only after an actual sample has established that direction.
        if let Some(previous) = events[..start].iter().rev().find(|event| {
            event.at_ticks < a.at_ticks
                && event.kind == InteractionKind::CaretActivity
                && repair.accepts(**event)
        }) {
            let previous_start =
                events.partition_point(|event| event.at_ticks <= previous.at_ticks);
            if previous.y.abs_diff(a.y) <= 8
                && previous.x.abs_diff(a.x) > 8
                && (i32::from(a.x) - i32::from(previous.x)).signum() != direction
                && continuous_activity(&events[previous_start..start], previous.at_ticks, tps)
            {
                continue;
            }
        }
        let (mut activity, mut coordinate, mut repaired_gap, mut safe) =
            (a.at_ticks, a.x, false, true);
        for event in &events[start..end] {
            if matches!(
                event.kind,
                InteractionKind::Click | InteractionKind::PointerDown
            ) {
                safe = false;
                break;
            }
            if matches!(
                event.kind,
                InteractionKind::CaretActivity | InteractionKind::TypingActivity
            ) {
                if event.at_ticks.saturating_sub(activity) > tps * 4 / 5 {
                    safe = false;
                    break;
                }
                activity = event.at_ticks;
            }
            if event.kind == InteractionKind::CaretActivity {
                if !repair.accepts(*event) {
                    repaired_gap = true;
                    continue;
                }
                let delta = i32::from(event.x) - i32::from(coordinate);
                if event.y.abs_diff(a.y) > 8 || (delta.abs() > 8 && delta.signum() != direction) {
                    safe = false;
                    break;
                }
                coordinate = event.x;
            }
        }
        if safe && repaired_gap {
            plan.caret_ramp_starts.push(left.at_ticks);
        }
    }
    // Every new segment must begin at the position reached by the previous
    // segment. Recompute boundaries rather than inserting sampled keyframes.
    for index in 1..plan.points.len() {
        let left = plan.points[index - 1];
        let right = plan.points[index];
        let (x, y) = super::super::motion::position_on_segment(
            left,
            Some(right),
            right.at_ticks,
            plan.smoothing_ticks,
            plan.caret_ramp_starts.binary_search(&left.at_ticks).is_ok(),
        );
        plan.points[index].x = x.clamp(0.0, 10_000.0) as u16;
        plan.points[index].y = y.clamp(0.0, 10_000.0) as u16;
    }
}
