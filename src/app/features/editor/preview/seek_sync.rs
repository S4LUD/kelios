use super::*;

/// Synchronizes source seeks and recording overlays without changing media ownership.
pub(super) fn use_preview_seek(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    preview_clip: Option<&kelios_project::TimelineClip>,
    timeline_ticks: u64,
    session: Signal<Option<EditorSessionInfo>>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    timeline_metadata: TimelineMetadata,
) {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let preview_seek = preview_clip.and_then(|clip| {
        let asset = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)?;
        let path = asset_paths
            .iter()
            .find(|location| location.asset_id == asset.id)
            .map(|location| location.path.as_str())?;
        Some((
            clip.id.clone(),
            editor_asset_source(path),
            clip.timeline_start_ticks as f64 / ticks_per_second,
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks) as f64
                / ticks_per_second,
            clip.source_start_ticks as f64 / ticks_per_second,
            clip.source_duration_ticks() as f64 / ticks_per_second,
        ))
    });
    let effect_pointer_overlay = project.pointer_overlay;
    let effect_baked_cursor = project.baked_cursor;
    let effect_cursor_size_percent = project.cursor_size_percent;
    let effect_ticks_per_second = project.timebase.ticks_per_second;
    let effect_recording_active = project.recording_source_time_at(timeline_ticks).is_some();
    let background_only = preview_clip.is_none();
    use_effect(move || {
        let timeline = playhead_seconds();
        let _project = session.read();
        if background_only && !playing() {
            spawn(async move {
                next_animation_frame().await;
                if playing() || playhead_seconds() != timeline {
                    return;
                }
                if let Some(active) = session.peek().as_ref() {
                    apply_editor_caption_overlay(&active.project, timeline);
                }
                seek_editor_media_to_timeline(timeline, false);
            });
        }
    });
    use_effect(move || {
        let timeline = playhead_seconds();
        let Some((clip_id, source, timeline_start, timeline_end, source_start, source_duration)) =
            preview_seek.as_ref()
        else {
            return;
        };
        let Some(media) = editor_preview_media() else {
            return;
        };
        if media.get_attribute("data-clip-id").as_deref() != Some(clip_id.as_str())
            || media.get_attribute("src").as_deref() != Some(source.as_str())
        {
            return;
        }
        let desired_source = *source_start
            + (timeline.clamp(*timeline_start, *timeline_end) - *timeline_start) * *source_duration
                / (*timeline_end - *timeline_start).max(0.000_001);
        if (media.current_time() - desired_source).abs() > 0.08 {
            media.set_current_time(desired_source.max(0.0));
        }
        if playing()
            && !editor_replay_pending()
            && timeline < *timeline_end
            && media.paused()
            && !media.ended()
        {
            let _ = media.play();
        }
        let mapped = timeline_metadata.read();
        let mapped_interactions = mapped
            .as_ref()
            .map(|value| value.0.as_slice())
            .unwrap_or(&[]);
        let mapped_plan = mapped.as_ref().and_then(|value| value.1.as_ref());
        apply_editor_auto_zoom(
            effect_recording_active.then_some(mapped_plan).flatten(),
            effect_ticks_per_second,
            timeline,
        );
        apply_editor_pointer_overlay(
            effect_recording_active && effect_pointer_overlay,
            effect_baked_cursor,
            effect_cursor_size_percent,
            mapped_interactions,
            mapped_plan,
            effect_ticks_per_second,
            timeline,
        );
        if let Some(project) = session.read().as_ref().map(|active| &active.project) {
            apply_editor_caption_overlay(project, timeline);
        }
    });
}
