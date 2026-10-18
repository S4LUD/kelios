use super::*;

pub(super) fn focus_distance(left: AutoZoomFocusPoint, right: AutoZoomFocusPoint) -> u16 {
    left.x.abs_diff(right.x).max(left.y.abs_diff(right.y))
}

pub(super) fn stable_focus_radius(scale_milli: u16) -> u16 {
    // About 12% of the visible source extent; tighter crops have less room.
    (1_200_000 / u32::from(scale_milli.max(1000))) as u16
}

pub(super) fn append_framing_point(
    segment: &mut AutoZoomSegment,
    point: AutoZoomFocusPoint,
    drag: Option<AutoZoomFramingPoint>,
    settings: AutoZoomSettings,
    clock: &impl Fn(u64) -> u64,
) {
    if segment.framing.is_empty() {
        return;
    }
    let frame = AutoZoomFramingPoint {
        at_ticks: point.at_ticks,
        x: point.x,
        y: point.y,
        scale_milli: drag.map_or(segment.scale_milli, |frame| frame.scale_milli),
        glide_ticks: clock(drag.map_or(settings.motion.focus_glide_ticks(), |frame| {
            frame.glide_ticks
        })),
    };
    if let Some(last) = segment.framing.last_mut()
        && last.at_ticks == frame.at_ticks
    {
        *last = frame;
    } else {
        segment.framing.push(frame);
    }
}

fn drag_box_frame(
    origin: InteractionEvent,
    samples: &[InteractionEvent],
    settings: AutoZoomSettings,
) -> Vec<(InteractionEvent, Option<AutoZoomFramingPoint>)> {
    if !samples
        .iter()
        .any(|point| origin.x.abs_diff(point.x).max(origin.y.abs_diff(point.y)) >= 60)
    {
        return Vec::new();
    }
    let mut bounds = [origin.x, origin.y, origin.x, origin.y];
    let mut result = Vec::new();
    for event in std::iter::once(&origin).chain(samples) {
        bounds[0] = bounds[0].min(event.x);
        bounds[1] = bounds[1].min(event.y);
        bounds[2] = bounds[2].max(event.x);
        bounds[3] = bounds[3].max(event.y);
        // Reserve space around the complete gesture. Never zoom back in
        // mid-drag merely because the pointer reverses direction.
        let left = f64::from(bounds[0].saturating_sub(800)) / 10_000.0;
        let top = f64::from(bounds[1].saturating_sub(800)) / 10_000.0;
        let right = f64::from(bounds[2].saturating_add(800).min(10_000)) / 10_000.0;
        let bottom = f64::from(bounds[3].saturating_add(800).min(10_000)) / 10_000.0;
        let scale = (1.0 / (right - left).max(bottom - top).max(0.001))
            .min(f64::from(settings.intensity.scale_milli()) / 1000.0)
            .max(1.0);
        // Round downward so the target crop contains the bounding rectangle.
        let scale_milli = (scale * 1000.0).floor() as u16;
        let extent = 1000.0 / f64::from(scale_milli);
        let focus = |minimum: f64, maximum: f64| -> u16 {
            if extent >= 1.0 {
                return 5000;
            }
            let offset = ((minimum + maximum - extent) / 2.0).clamp(0.0, 1.0 - extent);
            (offset / (1.0 - extent) * 10_000.0).round() as u16
        };
        let frame = AutoZoomFramingPoint {
            at_ticks: event.at_ticks,
            x: focus(left, right),
            y: focus(top, bottom),
            scale_milli,
            glide_ticks: match settings.motion {
                AutoZoomMotion::Smooth => 120_000,
                AutoZoomMotion::Responsive => 80_000,
            },
        };
        // Small motion inside the reserved margin does not animate the camera.
        if result.last().is_some_and(
            |(_, last): &(InteractionEvent, Option<AutoZoomFramingPoint>)| {
                last.is_some_and(|last| {
                    last.x.abs_diff(frame.x).max(last.y.abs_diff(frame.y)) < 50
                        && last.scale_milli.abs_diff(frame.scale_milli) < 10
                })
            },
        ) && event.kind != InteractionKind::PointerUp
        {
            continue;
        }
        result.push((*event, Some(frame)));
    }
    result
}

pub(super) fn drag_aware_activity(
    interactions: &[InteractionEvent],
    settings: AutoZoomSettings,
    duration: u64,
) -> Vec<(InteractionEvent, Option<AutoZoomFramingPoint>)> {
    let mut held = None;
    let mut samples = Vec::new();
    let mut ranges = Vec::new();
    let mut drag_targets = Vec::new();
    for event in interactions.iter().filter(|e| e.at_ticks <= duration) {
        match event.kind {
            InteractionKind::PointerDown => {
                if let Some(origin) = held.take() {
                    let frames = drag_box_frame(origin, &samples, settings);
                    if !frames.is_empty() {
                        ranges.push((origin.at_ticks, event.at_ticks));
                        drag_targets.extend(frames);
                    }
                }
                held = Some(*event);
                samples.clear();
            }
            InteractionKind::CursorMove if held.is_some() => samples.push(*event),
            InteractionKind::PointerUp => {
                if let Some(origin) = held.take() {
                    samples.push(*event);
                    let frames = drag_box_frame(origin, &samples, settings);
                    if !frames.is_empty() {
                        ranges.push((origin.at_ticks, event.at_ticks));
                        drag_targets.extend(frames);
                    }
                }
                samples.clear();
            }
            _ => {}
        }
    }
    if let Some(origin) = held {
        // Stop/cut/speed-run boundaries terminate an unfinished gesture.
        // Hold its final framing through that boundary without inventing a
        // new drag in the following clip.
        let last = samples.last().copied().unwrap_or(origin);
        samples.push(InteractionEvent {
            at_ticks: duration.saturating_sub(1),
            kind: InteractionKind::PointerUp,
            ..last
        });
        let frames = drag_box_frame(origin, &samples, settings);
        if !frames.is_empty() {
            ranges.push((origin.at_ticks, duration));
            drag_targets.extend(frames);
        }
    }
    drag_targets.extend(
        interactions
            .iter()
            .filter(|event| {
                event.at_ticks < duration
                    && matches!(
                        event.kind,
                        InteractionKind::Click | InteractionKind::TypingActivity | InteractionKind::CaretActivity
                    )
                    && ranges
                        .get(ranges.partition_point(|(_, end)| *end < event.at_ticks))
                        .is_none_or(|(start, _)| event.at_ticks < *start)
            })
            .map(|event| (*event, None)),
    );
    drag_targets.sort_by_key(|(event, _)| event.at_ticks);
    drag_targets.retain(|(event, _)| event.at_ticks < duration);
    drag_targets
}
