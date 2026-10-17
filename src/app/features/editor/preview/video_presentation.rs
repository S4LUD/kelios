use super::*;

pub(super) struct VideoPresentation {
    pub(super) source: String,
    pub(super) preview_filter_active: bool,
    pub(super) annotation_style: String,
    pub(super) media_style: String,
    pub(super) slot_a: Option<EditorPreviewVideo>,
    pub(super) slot_b: Option<EditorPreviewVideo>,
}

pub(super) fn video_presentation(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    preview_clip: Option<&kelios_project::TimelineClip>,
    next_visual_clip: Option<&kelios_project::TimelineClip>,
    path: Option<&str>,
    video_adjustments: kelios_project::VideoAdjustments,
    timeline_ticks: u64,
    timeline_metadata: TimelineMetadata,
    active_video_slot: Signal<bool>,
) -> VideoPresentation {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let project_duration = project.duration_seconds();
    let has_next_visual_clip = next_visual_clip.is_some();
    let source = path.map(editor_asset_source).unwrap_or_default();
    let visual = preview_clip.map(|clip| clip.visual).unwrap_or_default();
    let preview_filter_active = preview_clip.is_some()
        && (!video_adjustments.neutral()
            || preview_clip.is_some_and(|clip| {
                project
                    .clip_video_adjustments
                    .get(&clip.id)
                    .is_some_and(|settings| !settings.neutral())
            }));
    let mapped = timeline_metadata.read();
    let auto_zoom = project
        .recording_source_time_at(timeline_ticks)
        .and_then(|_| {
            mapped
                .as_ref()?
                .1
                .as_ref()
                .map(|plan| plan.transform_at(timeline_ticks))
        })
        .unwrap_or_default();
    let auto_zoom_transition = mapped.as_ref().and_then(|value| value.1.as_ref()).map_or(
        "",
        |_| "transition: clip-path 120ms ease, opacity 120ms ease, transform 0ms;",
    );
    let annotation_style = format!(
        "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: 50% 50%; transform: translate({:.2}%, {:.2}%) scale({:.5});",
        visual.crop_top as f64 / 100.0,
        visual.crop_right as f64 / 100.0,
        visual.crop_bottom as f64 / 100.0,
        visual.crop_left as f64 / 100.0,
        visual.opacity_milli as f64 / 1_000.0,
        visual.position_x_milli as f64 / 10.0,
        visual.position_y_milli as f64 / 10.0,
        visual.scale_milli as f64 / 1_000.0,
    );
    let media_style = format!(
        "{auto_zoom_transition} clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: {:.3}% {:.3}%; transform: translate({:.2}%, {:.2}%) scale({:.5});",
        visual.crop_top as f64 / 100.0,
        visual.crop_right as f64 / 100.0,
        visual.crop_bottom as f64 / 100.0,
        visual.crop_left as f64 / 100.0,
        visual.opacity_milli as f64 / 1_000.0,
        auto_zoom.focus_x * 100.0,
        auto_zoom.focus_y * 100.0,
        visual.position_x_milli as f64 / 10.0,
        visual.position_y_milli as f64 / 10.0,
        visual.scale_milli as f64 / 1_000.0 * auto_zoom.scale,
    );
    let clip_timeline_start = preview_clip.map_or(0.0, |clip| {
        clip.timeline_start_ticks as f64 / ticks_per_second
    });
    let clip_timeline_end = preview_clip.map_or(0.0, |clip| {
        clip.timeline_start_ticks
            .saturating_add(clip.duration_ticks) as f64
            / ticks_per_second
    });
    let clip_source_start = preview_clip.map_or(0.0, |clip| {
        clip.source_start_ticks as f64 / ticks_per_second
    });

    let next_video_preview = next_visual_clip.and_then(|next_clip| {
        let next_asset = project
            .assets
            .iter()
            .find(|asset| asset.id == next_clip.asset_id && asset.kind == AssetKind::Video)?;
        let next_path = asset_paths
            .iter()
            .find(|location| location.asset_id == next_asset.id)
            .map(|location| location.path.as_str())?;
        let next_visual = next_clip.visual;
        Some((
            next_clip.id.clone(),
            editor_asset_source(next_path),
            next_clip.source_start_ticks as f64 / ticks_per_second,
            next_clip.duration_ticks as f64 / ticks_per_second,
            format!(
                "clip-path: inset({:.2}% {:.2}% {:.2}% {:.2}%); opacity: {:.3}; transform-origin: 50% 50%; transform: translate({:.2}%, {:.2}%) scale({:.3});",
                next_visual.crop_top as f64 / 100.0,
                next_visual.crop_right as f64 / 100.0,
                next_visual.crop_bottom as f64 / 100.0,
                next_visual.crop_left as f64 / 100.0,
                next_visual.opacity_milli as f64 / 1_000.0,
                next_visual.position_x_milli as f64 / 10.0,
                next_visual.position_y_milli as f64 / 10.0,
                next_visual.scale_milli as f64 / 1_000.0,
            ),
        ))
    });
    let current_video = preview_clip.map(|clip| EditorPreviewVideo {
        clip_id: clip.id.clone(),
        source: source.clone(),
        timeline_start: clip_timeline_start,
        timeline_end: clip_timeline_end,
        source_start: clip_source_start,
        source_duration: clip.source_duration_ticks() as f64 / ticks_per_second,
        duration: clip_timeline_end - clip_timeline_start,
        project_duration,
        style: media_style.clone(),
        position_x_percent: visual.position_x_milli as f64 / 10.0,
        position_y_percent: visual.position_y_milli as f64 / 10.0,
        scale: visual.scale_milli as f64 / 1_000.0,
        active: true,
        has_next: has_next_visual_clip,
    });
    let next_video = next_video_preview.map(|(clip_id, source, source_start, duration, style)| {
        let next_visual = next_visual_clip.map(|clip| clip.visual).unwrap_or_default();
        EditorPreviewVideo {
            clip_id,
            source,
            timeline_start: next_visual_clip.map_or(clip_timeline_end,|clip|clip.timeline_start_ticks as f64/ticks_per_second),
            timeline_end: next_visual_clip.map_or(clip_timeline_end,|clip|clip.timeline_start_ticks as f64/ticks_per_second) + duration,
            source_start,
            source_duration: next_visual_clip
                .map(|clip| clip.source_duration_ticks() as f64 / ticks_per_second)
                .unwrap_or(duration),
            duration,
            project_duration,
            style,
            position_x_percent: next_visual.position_x_milli as f64 / 10.0,
            position_y_percent: next_visual.position_y_milli as f64 / 10.0,
            scale: next_visual.scale_milli as f64 / 1_000.0,
            active: false,
            has_next: false,
        }
    });
    let (slot_a, slot_b) = if active_video_slot() {
        (current_video, next_video)
    } else {
        (next_video, current_video)
    };

    VideoPresentation {
        source,
        preview_filter_active,
        annotation_style,
        media_style,
        slot_a,
        slot_b,
    }
}
