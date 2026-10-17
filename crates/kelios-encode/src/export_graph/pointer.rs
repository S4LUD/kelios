use super::*;

pub(super) fn append_pointer_overlays(
    project: &ProjectManifest,
    interactions: &[kelios_project::InteractionEvent],
    auto_zoom: Option<&kelios_project::AutoZoomPlan>,
    recording_ranges: &[(u64, u64)],
    fps: f64,
    pixel_scale: f64,
    generated_assets: &Path,
    inputs: &mut Vec<PathBuf>,
    graph: &mut Vec<String>,
    video_label: &mut String,
) -> Result<()> {
    let cursor_events = interactions
        .iter()
        .filter(|event| event.kind == kelios_project::InteractionKind::CursorMove)
        .collect::<Vec<_>>();
    let time = String::from("t");
    // Click feedback is generated at export resolution after the screen zoom,
    // so its circular edge never passes through the screen resampler.
    let visible = recording_ranges_expression(recording_ranges, "t", 1.0);
    for (sequence, click) in interactions
        .iter()
        .filter(|event| event.kind == kelios_project::InteractionKind::Click)
        .enumerate()
    {
        let start = ticks_seconds(click.at_ticks);
        let end = (start + 0.45).min(project.duration_seconds());
        if end <= start {
            continue;
        }
        let (zoom, focus_x, focus_y) = auto_zoom
            .map(|plan| {
                auto_zoom_state_expressions_in_window(
                    plan,
                    &time,
                    Some((
                        click.at_ticks,
                        click
                            .at_ticks
                            .saturating_add(450_000)
                            .min(project.duration_ticks),
                    )),
                )
            })
            .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
        let source = format!("ripple-source-{sequence}");
        let next = format!("pointer-ripple-{sequence}");
        let progress = format!("N/{:.6}", fps.max(1.0) * 0.45);
        let eased = format!(r"1-pow(1-({progress})\,3)");
        let radius = format!("10+34*({eased})");
        let distance = format!(r"abs(hypot(X-48\,Y-48)-({radius}))");
        let alpha = format!(r"230*(1-({progress}))*max(0\,min(1\,3.25-({distance})))");
        graph.push(format!(
            r"color=c=black@0.0:s=96x96:r={fps:.6}:d=0.45,format=rgba,geq=r='if(lte({distance}\,1.75)\,255\,10)':g='if(lte({distance}\,1.75)\,255\,10)':b='if(lte({distance}\,1.75)\,255\,10)':a='{alpha}',scale=w='max(2,96*{pixel_scale:.9})':h='max(2,96*{pixel_scale:.9})',setpts=PTS+{start:.9}/TB[{source}]"
        ));
        let raw_x = f64::from(click.x) / 10_000.0;
        let raw_y = f64::from(click.y) / 10_000.0;
        let mapped_x = format!("({focus_x})+({raw_x:.6}-({focus_x}))*({zoom})");
        let mapped_y = format!("({focus_y})+({raw_y:.6}-({focus_y}))*({zoom})");
        graph.push(format!(
            r"[{video_label}][{source}]overlay=x='main_w*({mapped_x})-overlay_w/2':y='main_h*({mapped_y})-overlay_h/2':enable='between(t\,{start:.9}\,{end:.9})*({visible})':eof_action=pass[{next}]"
        ));
        *video_label = next;
    }

    if project.baked_cursor {
        return Ok(());
    }

    let cursor_assets = crate::editor_pointer_export::prepare_cursor_assets(
        generated_assets,
        cursor_events.iter().map(|event| event.cursor),
    )?;
    let cursor_size = 32.0 * kelios_project::cursor_size_scale(project.cursor_size_percent);
    for (sequence, appearance) in [
        kelios_project::CursorAppearance::Arrow,
        kelios_project::CursorAppearance::Hand,
        kelios_project::CursorAppearance::Grabbing,
        kelios_project::CursorAppearance::Pencil,
        kelios_project::CursorAppearance::IBeam,
    ]
    .into_iter()
    .enumerate()
    {
        let Some(path) = cursor_assets.get(&appearance) else {
            continue;
        };
        let chunks = cursor_chunks(
            &cursor_events,
            appearance,
            project.duration_ticks,
            recording_ranges,
        );
        if chunks.is_empty() {
            continue;
        }
        let input = inputs.len();
        inputs.push(path.clone());
        let cursor_source = format!("pointer-cursor-source-{sequence}");
        let (cursor_zoom, _, _) = auto_zoom
            .map(|plan| auto_zoom_state_expressions(plan, &time))
            .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
        graph.push(format!(
            "[{input}:v:0]format=rgba,loop=loop=-1:size=1:start=0,setpts=N/{fps:.6}/TB,scale=w='max(2,{cursor_size}*{pixel_scale:.9}*({cursor_zoom}))':h='max(2,{cursor_size}*{pixel_scale:.9}*({cursor_zoom}))':eval=frame[{cursor_source}]"
        ));
        let cursor_labels = if chunks.len() == 1 {
            vec![cursor_source]
        } else {
            let labels = (0..chunks.len())
                .map(|chunk| format!("pointer-cursor-source-{sequence}-{chunk}"))
                .collect::<Vec<_>>();
            graph.push(format!(
                "[{}]split={}{}",
                cursor_source,
                labels.len(),
                labels
                    .iter()
                    .map(|label| format!("[{label}]"))
                    .collect::<String>()
            ));
            labels
        };
        let (hotspot_x, hotspot_y) = cursor_hotspot(appearance);
        let hotspot_x = f64::from(hotspot_x) / 32.0;
        let hotspot_y = f64::from(hotspot_y) / 32.0;
        for (chunk_sequence, (chunk, cursor)) in chunks.into_iter().zip(cursor_labels).enumerate() {
            let (zoom, focus_x, focus_y) = auto_zoom
                .map(|plan| {
                    auto_zoom_state_expressions_in_window(
                        plan,
                        &time,
                        Some((
                            cursor_events[chunk.start].at_ticks,
                            if chunk.point_end == cursor_events.len() {
                                project.duration_ticks
                            } else {
                                cursor_events[chunk.point_end - 1].at_ticks
                            },
                        )),
                    )
                })
                .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
            let cursor_points = cursor_events[chunk.start..chunk.point_end]
                .iter()
                .map(|event| kelios_project::AutoZoomFocusPoint {
                    at_ticks: event.at_ticks,
                    x: event.x,
                    y: event.y,
                })
                .collect::<Vec<_>>();
            let cursor_x = focus_expression(&cursor_points, &time, true);
            let cursor_y = focus_expression(&cursor_points, &time, false);
            let mapped_x = format!("({focus_x})+(({cursor_x})-({focus_x}))*({zoom})");
            let mapped_y = format!("({focus_y})+(({cursor_y})-({focus_y}))*({zoom})");
            let next = format!("pointer-cursor-{sequence}-{chunk_sequence}");
            graph.push(format!(
                "[{video_label}][{cursor}]overlay=x='main_w*({mapped_x})-overlay_w*{hotspot_x:.6}':y='main_h*({mapped_y})-overlay_h*{hotspot_y:.6}':enable='{}':eof_action=pass[{next}]",
                chunk.intervals.join("+")
            ));
            *video_label = next;
        }
    }
    Ok(())
}

pub(super) const MAX_CURSOR_EVENTS_PER_EXPRESSION: usize = 24;

pub(super) struct CursorChunk {
    pub(super) start: usize,
    pub(super) point_end: usize,
    pub(super) intervals: Vec<String>,
}

pub(super) fn cursor_chunks(
    events: &[&kelios_project::InteractionEvent],
    appearance: kelios_project::CursorAppearance,
    duration_ticks: u64,
    recording_ranges: &[(u64, u64)],
) -> Vec<CursorChunk> {
    (0..events.len())
        .step_by(MAX_CURSOR_EVENTS_PER_EXPRESSION)
        .filter_map(|start| {
            let end = (start + MAX_CURSOR_EVENTS_PER_EXPRESSION).min(events.len());
            let intervals = events[start..end]
                .iter()
                .enumerate()
                .filter(|(_, event)| event.cursor == appearance)
                .flat_map(|(offset, event)| {
                    let index = start + offset;
                    let interval_end = events
                        .get(index + 1)
                        .map_or(duration_ticks, |next| next.at_ticks)
                        .max(event.at_ticks);
                    recording_ranges
                        .iter()
                        .filter_map(move |(range_start, range_end)| {
                            let visible_start = event.at_ticks.max(*range_start);
                            let visible_end = interval_end.min(*range_end);
                            (visible_end > visible_start).then(|| {
                                format!(
                                    "gte(t\\,{:.9})*lt(t\\,{:.9})",
                                    ticks_seconds(visible_start),
                                    ticks_seconds(visible_end)
                                )
                            })
                        })
                })
                .collect::<Vec<_>>();
            (!intervals.is_empty()).then_some(CursorChunk {
                start,
                // One look-ahead point keeps interpolation continuous at the
                // boundary while bounding each FFmpeg expression's depth.
                point_end: (end + 1).min(events.len()),
                intervals,
            })
        })
        .collect()
}

pub(super) fn recording_ranges_expression(
    ranges: &[(u64, u64)],
    time: &str,
    time_scale: f64,
) -> String {
    if ranges.is_empty() {
        return String::from("0");
    }
    ranges
        .iter()
        .map(|(start, end)| {
            let start = ticks_seconds(*start) * time_scale;
            let end = ticks_seconds(*end) * time_scale;
            format!("gte({time}\\,{start:.9})*lt({time}\\,{end:.9})")
        })
        .collect::<Vec<_>>()
        .join("+")
}

pub(super) fn cursor_hotspot(appearance: kelios_project::CursorAppearance) -> (u8, u8) {
    match appearance {
        kelios_project::CursorAppearance::Arrow => (5, 5),
        kelios_project::CursorAppearance::Hand => (11, 3),
        kelios_project::CursorAppearance::Grabbing => (16, 16),
        kelios_project::CursorAppearance::Pencil => (3, 29),
        kelios_project::CursorAppearance::IBeam => (16, 16),
        kelios_project::CursorAppearance::Hidden => (0, 0),
    }
}
