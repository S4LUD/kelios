use super::*;

pub(super) fn move_clip_pointer(
    event: PointerEvent,
    clip_id: &str,
    pointer_project: &ProjectManifest,
    audio_min_start: u64,
    audio_max_end: u64,
    signals: ClipInteractionSignals,
    scale: TimelineScale,
) {
    let ClipInteractionSignals {
        magnetic_snapping,
        session,
        busy,
        error,
        can_undo,
        can_redo,
        playhead_seconds,
        mut dragging_clip,
        ..
    } = signals;
    let TimelineScale {
        duration,
        ticks_per_second,
        duration_seconds,
        frame_rate_numerator,
        frame_rate_denominator,
    } = scale;

    if timeline_selection::move_pointer(&event) {
        return;
    }
    let Some(mut drag) = dragging_clip
        .read()
        .as_ref()
        .filter(|drag| {
            drag.clip_id == clip_id
                && !drag.committing
                && drag.pointer_id == event.data().pointer_id()
        })
        .cloned()
    else {
        return;
    };
    if !event
        .data()
        .held_buttons()
        .contains(dioxus::html::input_data::MouseButton::Primary)
    {
        finish_timeline_clip_drag(
            dragging_clip,
            event.data().pointer_id(),
            true,
            session,
            busy,
            error,
            can_undo,
            can_redo,
        );
        return;
    }
    let point = event.data().client_coordinates();
    if !drag.activate_at(point.x, point.y) {
        return;
    }
    let Some(ruler_width) = editor_timeline_ruler()
        .map(|ruler| f64::from(ruler.client_width()))
        .filter(|width| *width > 0.0)
    else {
        return;
    };
    let time_map=TimelineTimeMap::new(pointer_project);
    let image_resize=pointer_project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Screen|TrackKind::Media)).flat_map(|track|&track.clips).find(|clip|clip.id==drag.clip_id)
        .is_some_and(|clip|pointer_project.assets.iter().any(|asset|asset.id==clip.asset_id && asset.kind==AssetKind::Image));
    let anchor=if matches!(drag.kind,TimelineClipDragKind::TrimEnd) {drag.original_start_ticks.saturating_add(drag.original_duration_ticks)}else{drag.original_start_ticks};
    let delta_ticks = time_map.drag_delta(anchor,event.data().client_coordinates().x-drag.pointer_start_x,ruler_width);
    let snap_ticks = |raw_ticks: f64| {
        let snapped_seconds = snap_timeline_seconds(
            raw_ticks / f64::from(ticks_per_second.max(1)),
            if image_resize && matches!(drag.kind,TimelineClipDragKind::TrimEnd) {
                (raw_ticks/f64::from(ticks_per_second.max(1))).max(duration_seconds)
            } else if drag.audio && matches!(drag.kind, TimelineClipDragKind::TrimEnd) {
                audio_max_end as f64 / f64::from(ticks_per_second.max(1))
            } else {
                duration_seconds
            },
            frame_rate_numerator,
            frame_rate_denominator,
        );
        (snapped_seconds * f64::from(ticks_per_second.max(1))).round() as u64
    };
    let minimum_ticks = ((u64::from(ticks_per_second.max(1))
        * u64::from(frame_rate_denominator.max(1)))
        / u64::from(frame_rate_numerator.max(1)))
    .max(1);
    match drag.kind {
        TimelineClipDragKind::Move => {
            let maximum = if drag.audio {
                duration
            } else {
                duration.saturating_sub(drag.original_duration_ticks)
            };
            let raw = (drag.original_start_ticks as f64 + delta_ticks).clamp(0.0, maximum as f64);
            // Small sideways pointer jitter during a vertical
            // lane move must not re-snap the original timing.
            drag.proposed_start_ticks = if drag.original_track_id.is_some()
                && (event.data().client_coordinates().x - drag.pointer_start_x).abs() <= 6.0
            {
                drag.original_start_ticks
            } else {
                snap_ticks(raw).min(maximum)
            };
            drag.proposed_duration_ticks = drag.original_duration_ticks;
            if drag.original_track_id.is_some() {
                let point = event.data().client_coordinates();
                drag.target_track_id = element_track_at_pointer(point.x, point.y, drag.audio);
                drag.drop_valid = drag.target_track_id.as_ref().is_some_and(|track_id| {
                    if drag.audio {
                        pointer_project
                            .validate_audio_track_move(
                                &drag.clip_id,
                                track_id,
                                drag.proposed_start_ticks,
                            )
                            .is_ok()
                    } else {
                        pointer_project
                            .validate_element_track_move(
                                &drag.clip_id,
                                track_id,
                                drag.proposed_start_ticks,
                            )
                            .is_ok()
                    }
                });
            }
        }
        TimelineClipDragKind::TrimStart => {
            let original_end = drag
                .original_start_ticks
                .saturating_add(drag.original_duration_ticks);
            let maximum = original_end.saturating_sub(minimum_ticks);
            let minimum = if drag.audio || image_resize { audio_min_start } else { 0 };
            let raw = (drag.original_start_ticks as f64 + delta_ticks)
                .clamp(minimum.min(maximum) as f64, maximum as f64);
            drag.proposed_start_ticks = snap_ticks(raw).min(maximum);
            drag.proposed_duration_ticks = original_end
                .saturating_sub(drag.proposed_start_ticks)
                .max(minimum_ticks);
        }
        TimelineClipDragKind::TrimEnd => {
            let maximum_end = if drag.audio || image_resize { audio_max_end } else { duration };
            let minimum_end = drag
                .original_start_ticks
                .saturating_add(minimum_ticks)
                .min(maximum_end);
            let original_end = drag
                .original_start_ticks
                .saturating_add(drag.original_duration_ticks);
            let raw =
                (original_end as f64 + delta_ticks).clamp(minimum_end as f64, maximum_end as f64);
            let proposed_end = snap_ticks(raw).clamp(minimum_end, maximum_end);
            drag.proposed_start_ticks = drag.original_start_ticks;
            drag.proposed_duration_ticks = proposed_end
                .saturating_sub(drag.original_start_ticks)
                .max(minimum_ticks);
        }
    }
    drag.snap_target = None;
    let vertical_lane_move = matches!(drag.kind, TimelineClipDragKind::Move)
        && drag.original_track_id.is_some()
        && (point.x - drag.pointer_start_x).abs() <= 6.0;
    if magnetic_snapping()
        && !event.modifiers().alt()
        && !vertical_lane_move
    {
        let playhead = (editor_playback_timeline_seconds()
            .unwrap_or(playhead_seconds())
            .max(0.0)
            * f64::from(ticks_per_second.max(1)))
        .round() as u64;
        let video_end = pointer_project
            .tracks
            .iter()
            .filter(|track| track.kind == TrackKind::Screen)
            .flat_map(|track| &track.clips)
            .map(|clip| {
                clip.timeline_start_ticks
                    .saturating_add(clip.duration_ticks)
            })
            .max()
            .unwrap_or(duration);
        let mut targets = vec![playhead, video_end, duration, 0];
        for clip in pointer_project.tracks.iter().flat_map(|track|&track.clips).filter(|clip|clip.id!=drag.clip_id) {
            for cue in pointer_project.story_cues_for_clip(clip) {targets.extend([cue.start_ticks,cue.end_ticks]);}
        }
        for segment in pointer_project.transcripts.iter().flat_map(|t| &t.segments) {
            targets.push(segment.start_ticks);
            targets.push(segment.end_ticks);
        }
        for clip in pointer_project
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| clip.id != drag.clip_id)
        {
            targets.push(clip.timeline_start_ticks);
            targets.push(
                clip.timeline_start_ticks
                    .saturating_add(clip.duration_ticks),
            );
        }
        let original_end = drag
            .original_start_ticks
            .saturating_add(drag.original_duration_ticks);
        let (raw, bounds, offset) = match drag.kind {
            TimelineClipDragKind::Move => (
                drag.original_start_ticks as f64 + delta_ticks,
                0..=if drag.audio {
                    duration
                } else {
                    duration.saturating_sub(drag.original_duration_ticks)
                },
                Some(drag.original_duration_ticks),
            ),
            TimelineClipDragKind::TrimStart => {
                let max = original_end.saturating_sub(minimum_ticks);
                (
                    (drag.original_start_ticks as f64) + delta_ticks,
                    if drag.audio || image_resize {
                        audio_min_start.min(max)
                    } else {
                        0
                    }..=max,
                    None,
                )
            }
            TimelineClipDragKind::TrimEnd => {
                let max = if drag.audio || image_resize { audio_max_end } else { duration };
                (
                    original_end as f64 + delta_ticks,
                    drag.original_start_ticks
                        .saturating_add(minimum_ticks)
                        .min(max)..=max,
                    None,
                )
            }
        };
        if let Some((position, target)) = magnetic_snap_position_with_distance(
            raw,
            bounds,
            offset,
            &targets,
            8.0 * time_map.display_duration() as f64 / ruler_width,
            |position| {
                if matches!(drag.kind, TimelineClipDragKind::Move) {
                    if drag.original_track_id.is_none() {
                        return true;
                    }
                    let Some(track) = drag.target_track_id.as_ref() else {
                        return false;
                    };
                    return if drag.audio {
                        pointer_project
                            .validate_audio_track_move(&drag.clip_id, track, position)
                            .is_ok()
                    } else {
                        pointer_project
                            .validate_element_track_move(&drag.clip_id, track, position)
                            .is_ok()
                    };
                }
                if (!drag.audio && !image_resize) || drag.ripple {
                    return true;
                }
                let (start, end) = if matches!(drag.kind, TimelineClipDragKind::TrimStart) {
                    (position, original_end)
                } else {
                    (drag.original_start_ticks, position)
                };
                pointer_project
                    .tracks
                    .iter()
                    .find(|track| track.clips.iter().any(|clip| clip.id == drag.clip_id))
                    .is_some_and(|track| {
                        track.clips.iter().all(|clip| {
                            clip.id == drag.clip_id
                                || end <= clip.timeline_start_ticks
                                || start
                                    >= clip
                                        .timeline_start_ticks
                                        .saturating_add(clip.duration_ticks)
                        })
                    })
            },
            |a,b|time_map.distance(a,b),
        ) {
            match drag.kind {
                TimelineClipDragKind::Move => drag.proposed_start_ticks = position,
                TimelineClipDragKind::TrimStart => {
                    drag.proposed_start_ticks = position;
                    drag.proposed_duration_ticks = original_end - position;
                }
                TimelineClipDragKind::TrimEnd => {
                    drag.proposed_duration_ticks = position - drag.original_start_ticks
                }
            }
            drag.snap_target = Some(target);
            // A snap can turn a nearby blocked drop into a valid
            // exact-fit placement. Refresh its feedback together.
            if matches!(drag.kind, TimelineClipDragKind::Move) && drag.original_track_id.is_some() {
                drag.drop_valid = true;
            }
        }
    }
    dragging_clip.set(Some(drag));
}
