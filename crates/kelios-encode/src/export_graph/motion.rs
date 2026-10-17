use super::*;

pub(super) fn auto_zoom_expressions(
    plan: &kelios_project::AutoZoomPlan,
    fps: f64,
) -> (String, String, String, String, String) {
    let time = format!("(on/{:.9})", fps.max(1.0));
    let (zoom, focus_x, focus_y) = auto_zoom_state_expressions(plan, &time);
    let x = format!(r"iw*({focus_x})*(1-1/zoom)");
    let y = format!(r"ih*({focus_y})*(1-1/zoom)");
    (zoom, x, y, focus_x, focus_y)
}

pub(super) fn auto_zoom_state_expressions(
    plan: &kelios_project::AutoZoomPlan,
    time: &str,
) -> (String, String, String) {
    auto_zoom_state_expressions_in_window(plan, time, None)
}

pub(super) fn auto_zoom_state_expressions_in_window(
    plan: &kelios_project::AutoZoomPlan,
    time: &str,
    window: Option<(u64, u64)>,
) -> (String, String, String) {
    let mut zoom = String::from("1");
    let mut focus_x = String::from("0.5");
    let mut focus_y = String::from("0.5");
    for segment in plan.segments.iter().rev().filter(|segment| {
        window.is_none_or(|(start, end)| segment.start_ticks <= end && segment.end_ticks >= start)
    }) {
        let start = ticks_seconds(segment.start_ticks);
        let enter_until = ticks_seconds(segment.enter_until_ticks);
        let hold = ticks_seconds(segment.hold_until_ticks);
        let end = ticks_seconds(segment.end_ticks);
        let enter = normalized_expression(time, start, enter_until);
        let exit = normalized_expression(time, hold, end);
        let enter_eased = motion_easing_expression(&enter, plan.settings.motion);
        let exit_eased = format!(
            "1-({})",
            motion_easing_expression(&exit, plan.settings.motion)
        );
        let eased = format!(
            r"if(lt({time}\,{enter_until:.9})\,{enter_eased}\,if(gt({time}\,{hold:.9})\,{exit_eased}\,1))"
        );
        let target = f64::from(segment.scale_milli) / 1_000.0;
        let mut segment_x = auto_zoom_focus_expression(
            &segment.focus,
            time,
            true,
            plan.settings.motion,
            segment
                .focus_glide_ticks
                .unwrap_or_else(|| plan.settings.motion.focus_glide_ticks()),
        );
        let mut segment_y = auto_zoom_focus_expression(
            &segment.focus,
            time,
            false,
            plan.settings.motion,
            segment
                .focus_glide_ticks
                .unwrap_or_else(|| plan.settings.motion.focus_glide_ticks()),
        );
        if segment.framing.is_empty() {
            zoom = format!(
                r"if(between({time}\,{start:.9}\,{end:.9})\,1+{:.6}*({eased})\,{zoom})",
                target - 1.0
            );
        } else {
            let (scale, x, y) =
                auto_zoom_framing_expressions(&segment.framing, time, plan.settings.motion);
            segment_x = x;
            segment_y = y;
            zoom = format!(
                r"if(between({time}\,{start:.9}\,{end:.9})\,1+(({scale})-1)*({eased})\,{zoom})"
            );
        }
        focus_x = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,{segment_x}\,{focus_x})");
        focus_y = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,{segment_y}\,{focus_y})");
    }
    (zoom, focus_x, focus_y)
}

pub(super) fn normalized_expression(time: &str, start: f64, end: f64) -> String {
    if end <= start {
        return String::from("1");
    }
    format!(r"max(0\,min(1\,({time}-{start:.9})/{:.9}))", end - start)
}

pub(super) fn motion_easing_expression(
    progress: &str,
    motion: kelios_project::AutoZoomMotion,
) -> String {
    match motion {
        kelios_project::AutoZoomMotion::Smooth => {
            format!("({progress})*({progress})*(3-2*({progress}))")
        }
        kelios_project::AutoZoomMotion::Responsive => {
            let omega = 9.0_f64;
            let end = 1.0 - (1.0 + omega) * (-omega).exp();
            format!("(1-(1+{omega:.3}*({progress}))*exp(-{omega:.3}*({progress})))/{end:.9}")
        }
    }
}

pub(super) fn focus_expression(
    points: &[kelios_project::AutoZoomFocusPoint],
    time: &str,
    horizontal: bool,
) -> String {
    let Some(first) = points.first() else {
        return String::from("0.5");
    };
    let coordinate = |point: &kelios_project::AutoZoomFocusPoint| {
        f64::from(if horizontal { point.x } else { point.y }) / 10_000.0
    };
    let mut expression = format!("{:.6}", coordinate(points.last().unwrap_or(first)));
    for pair in points.windows(2).rev() {
        let left = pair[0];
        let right = pair[1];
        let start = ticks_seconds(left.at_ticks);
        let end = ticks_seconds(right.at_ticks);
        let left_value = coordinate(&left);
        let interpolation = if right.at_ticks.saturating_sub(left.at_ticks)
            <= kelios_project::MAX_CURSOR_INTERPOLATION_TICKS
        {
            let progress = normalized_expression(time, start, end);
            let delta = coordinate(&right) - left_value;
            format!("{left_value:.6}+{delta:.6}*({progress})")
        } else {
            format!("{left_value:.6}")
        };
        expression = format!(r"if(lt({time}\,{end:.9})\,{interpolation}\,{expression})");
    }
    format!(
        r"if(lt({time}\,{:.9})\,{:.6}\,{expression})",
        ticks_seconds(first.at_ticks),
        coordinate(first)
    )
}

pub(super) fn auto_zoom_focus_expression(
    points: &[kelios_project::AutoZoomFocusPoint],
    time: &str,
    horizontal: bool,
    motion: kelios_project::AutoZoomMotion,
    glide_ticks: u64,
) -> String {
    let Some(first) = points.first() else {
        return String::from("0.5");
    };
    let coordinate = |point: &kelios_project::AutoZoomFocusPoint| {
        f64::from(if horizontal { point.x } else { point.y }) / 10_000.0
    };
    let mut expression = format!("{:.6}", coordinate(first));
    for transition in
        kelios_project::auto_zoom_focus_transitions(points, motion, glide_ticks).skip(1)
    {
        let start = ticks_seconds(transition.start_ticks);
        let progress = normalized_expression(
            time,
            start,
            start + ticks_seconds(transition.duration_ticks),
        );
        let eased = motion_easing_expression(&progress, motion);
        let left_value = if horizontal {
            transition.from_x
        } else {
            transition.from_y
        };
        let delta = if horizontal {
            transition.to_x
        } else {
            transition.to_y
        } - left_value;
        let interpolation = format!("{left_value:.12}+{delta:.12}*({eased})");
        expression = format!(r"if(lt({time}\,{start:.9})\,{expression}\,{interpolation})");
    }
    expression
}

pub(super) fn auto_zoom_framing_expressions(
    points: &[kelios_project::AutoZoomFramingPoint],
    time: &str,
    motion: kelios_project::AutoZoomMotion,
) -> (String, String, String) {
    let mut values = [Vec::new(), Vec::new(), Vec::new()];
    let mut transitions = kelios_project::auto_zoom_framing_transitions(points, motion).peekable();
    let mut first = true;
    while let Some(transition) = transitions.next() {
        let start = ticks_seconds(transition.start_ticks);
        let end = ticks_seconds(
            transition
                .start_ticks
                .saturating_add(transition.duration_ticks),
        );
        let progress = motion_easing_expression(&normalized_expression(time, start, end), motion);
        let condition = match transitions.peek() {
            Some(next) if first => format!(r"lt({time}\,{:.9})", ticks_seconds(next.start_ticks)),
            Some(next) => format!(
                r"gte({time}\,{start:.9})*lt({time}\,{:.9})",
                ticks_seconds(next.start_ticks)
            ),
            None if first => "1".into(),
            None => format!(r"gte({time}\,{start:.9})"),
        };
        let from = [
            transition.from.scale,
            transition.from.focus_x,
            transition.from.focus_y,
        ];
        let to = [
            transition.to.scale,
            transition.to.focus_x,
            transition.to.focus_y,
        ];
        for axis in 0..3 {
            values[axis].push(format!(
                r"if({condition}\,{:.12}+{:.12}*({progress})\,0)",
                from[axis],
                to[axis] - from[axis]
            ));
        }
        first = false;
    }
    // Balanced sums avoid deeply nested conditional expressions on long drags.
    fn balanced_sum(terms: &[String]) -> String {
        match terms.len() {
            0 => "0".into(),
            1 => terms[0].clone(),
            count => {
                let mid = count / 2;
                format!(
                    "({})+({})",
                    balanced_sum(&terms[..mid]),
                    balanced_sum(&terms[mid..])
                )
            }
        }
    }
    (
        balanced_sum(&values[0]),
        balanced_sum(&values[1]),
        balanced_sum(&values[2]),
    )
}
