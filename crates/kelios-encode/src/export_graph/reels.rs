use super::*;

/// Compose only at the output boundary. Source time, transitions and all audio
/// stay in their existing pipeline; no clip or camera layout is rewritten.
pub(super) fn append(
    context: &CanvasOutputContext<'_>,
    inputs: &mut Vec<PathBuf>,
    graph: &mut Vec<String>,
    label: &mut String,
) -> Result<()> {
    let project = context.project;
    let (cw, ch) = project
        .output_canvas
        .dimensions(context.source_size.0, context.source_size.1);
    let clips = project.reels_camera_clips().collect::<Vec<_>>();
    let tps = f64::from(project.timebase.ticks_per_second);
    let cover = |w, h| {
        format!(
            "scale={w}:{h}:force_original_aspect_ratio=increase:flags=lanczos,crop={w}:{h}:exact=1,setsar=1"
        )
    };
    if clips.is_empty() {
        graph.push(format!("[{label}]{}[reelsout]", cover(cw, ch)));
        *label = "reelsout".into();
        return Ok(());
    }
    let regions = project.output_canvas.reels_regions(true);
    let camera_top = regions.camera.is_some_and(|region| region.y_milli == 0);
    let top_height = (ch / 4 * 2).max(2);
    let (camera_y, camera_height, main_y, main_height) = if camera_top {
        (0, top_height, top_height, ch - top_height)
    } else {
        (top_height, ch - top_height, 0, top_height)
    };
    let active = clips
        .iter()
        .map(|clip| {
            format!(
                "gte(t,{:.9})*lt(t,{:.9})",
                clip.timeline_start_ticks as f64 / tps,
                clip.timeline_start_ticks
                    .saturating_add(clip.duration_ticks) as f64
                    / tps
            )
        })
        .collect::<Vec<_>>()
        .join("+");
    graph.push(format!("[{label}]split=2[reelsfullinput][reelshalfinput]"));
    graph.push(format!("[reelsfullinput]{}[reelsfull]", cover(cw, ch)));
    graph.push(format!(
        "[reelshalfinput]{}[reelshalf]",
        cover(cw, main_height)
    ));
    graph.push(format!(
        "[reelsfull][reelshalf]overlay=0:{main_y}:enable='{active}':eof_action=pass[reelsbase]"
    ));
    *label = "reelsbase".into();
    let mut camera_inputs = HashMap::new();
    for (index, clip) in clips.into_iter().enumerate() {
        let path = context
            .assets
            .get(&clip.asset_id)
            .context("Reels camera asset is unavailable")?;
        let input = if let Some(index) = camera_inputs.get(&clip.asset_id) {
            *index
        } else {
            let index = inputs.len();
            inputs.push(path.clone());
            camera_inputs.insert(clip.asset_id.clone(), index);
            index
        };
        let timeline = clip.timeline_start_ticks as f64 / tps;
        let duration = clip.duration_ticks as f64 / tps;
        let source = clip.source_start_ticks as f64 / tps;
        let source_duration = clip.source_duration_ticks() as f64 / tps;
        let opacity = f64::from(clip.visual.opacity_milli) / 1000.0;
        graph.push(format!("[{input}:v:0]trim=start={source:.9}:duration={source_duration:.9},setpts=(PTS-STARTPTS)*{:.12}+{timeline:.9}/TB,{},format=rgba,colorchannelmixer=aa={opacity:.6}[reelscamera{index}]",
            duration/source_duration,cover(cw,camera_height)));
        graph.push(format!("[{label}][reelscamera{index}]overlay=0:{camera_y}:enable='gte(t,{timeline:.9})*lt(t,{:.9})':eof_action=pass:repeatlast=0[reelscomposed{index}]",timeline+duration));
        *label = format!("reelscomposed{index}");
    }
    Ok(())
}
