use super::*;

pub(super) fn playhead_after_timeline_change(
    previous: &ProjectManifest,
    updated: &ProjectManifest,
    timeline_seconds: f64,
) -> f64 {
    let ticks_per_second = f64::from(previous.timebase.ticks_per_second.max(1));
    let old_tick = (timeline_seconds.max(0.0) * ticks_per_second).round() as u64;
    if old_tick >= previous.duration_ticks {
        return updated.duration_seconds();
    }
    let previous_clip = previous
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .and_then(|track| {
            track
                .clips
                .iter()
                .filter(|clip| clip.timeline_start_ticks <= old_tick)
                .max_by_key(|clip| clip.timeline_start_ticks)
        });
    let Some(previous_clip) = previous_clip else {
        return timeline_seconds.min(updated.duration_seconds());
    };
    let updated_clip = updated
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter())
        .find(|clip| clip.id == previous_clip.id);
    let Some(updated_clip) = updated_clip else {
        return timeline_seconds.min(updated.duration_seconds());
    };
    let old_offset = old_tick.saturating_sub(previous_clip.timeline_start_ticks);
    let within_clip = old_offset.min(previous_clip.duration_ticks);
    let source_tick = previous_clip
        .source_start_ticks
        .saturating_add(previous_clip.source_offset_at(within_clip));
    let source_offset = source_tick
        .saturating_sub(updated_clip.source_start_ticks)
        .min(updated_clip.source_duration_ticks());
    let old_gap_offset = old_offset.saturating_sub(previous_clip.duration_ticks);
    let gap_offset = match (previous_clip.transition_out, updated_clip.transition_out) {
        (Some(old), Some(new)) if old.inserted && new.inserted && old.duration_ticks > 0 => {
            ((u128::from(old_gap_offset.min(old.duration_ticks)) * u128::from(new.duration_ticks))
                / u128::from(old.duration_ticks)) as u64
        }
        _ => old_gap_offset,
    };
    let mapped = updated_clip
        .timeline_start_ticks
        .saturating_add(updated_clip.timeline_offset_at(source_offset))
        .saturating_add(gap_offset)
        .min(updated.duration_ticks);
    mapped as f64 / f64::from(updated.timebase.ticks_per_second.max(1))
}

pub(crate) fn submit_editor_track_speed_edit(
    track_id: String,
    speed_milli: u16,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    mut playing: Signal<bool>,
    mut playhead_seconds: Signal<f64>,
) {
    if queue_editor_edit(
        EditOperation::SetTrackSpeed {
            track_id: track_id.clone(),
            speed_milli,
        },
        session,
    ) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session
        .read()
        .as_ref()
        .map(|active| active.output_path.clone());
    let expected_session_id = session
        .read()
        .as_ref()
        .and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs {
            operation: EditOperation::SetTrackSpeed {
                track_id,
                speed_milli,
            },
            expected_output_path,
            expected_session_id,
        })
        .unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("apply_editor_edit", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                let resume = playing();
                if resume {
                    toggle_editor_preview(playing, playhead_seconds);
                }
                let current = playhead_seconds();
                let target = session
                    .read()
                    .as_ref()
                    .map(|active| {
                        playhead_after_timeline_change(&active.project, &result.project, current)
                    })
                    .unwrap_or(current);
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                playhead_seconds.set(target);
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
                next_animation_frame().await;
                seek_editor_media_to_timeline(target, false);
                if resume {
                    playing.set(true);
                    if let Some(camera) = editor_preview_camera() {
                        let _ = camera.set_attribute("data-playback-enabled", "true");
                    }
                    seek_editor_media_to_timeline(target, true);
                    if let Some(media) = editor_preview_media() {
                        let _ = media.play();
                    }
                }
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not change the video track speed.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(crate) struct EditorTrackMuteSignals {
    pub session: Signal<Option<EditorSessionInfo>>,
    pub busy: Signal<bool>,
    pub error: Signal<String>,
    pub can_undo: Signal<bool>,
    pub can_redo: Signal<bool>,
    pub playing: Signal<bool>,
    pub playhead_seconds: Signal<f64>,
}

pub(crate) fn submit_editor_track_mute(
    track_id: String,
    muted: bool,
    signals: EditorTrackMuteSignals,
) {
    let EditorTrackMuteSignals {
        mut session,
        mut busy,
        mut error,
        mut can_undo,
        mut can_redo,
        playing,
        playhead_seconds,
    } = signals;
    if queue_editor_edit(
        EditOperation::SetTrackMuted {
            track_id: track_id.clone(),
            muted,
        },
        session,
    ) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session
        .read()
        .as_ref()
        .map(|active| active.output_path.clone());
    let expected_session_id = session
        .read()
        .as_ref()
        .and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let operation = EditOperation::SetTrackMuted { track_id, muted };
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs {
            operation,
            expected_output_path,
            expected_session_id,
        })
        .unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("apply_editor_edit", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);

                // Let Dioxus apply the new data-muted attributes, then align
                // every audio element with the uninterrupted video clock.
                next_animation_frame().await;
                let timeline = editor_preview_media()
                    .map(|media| editor_media_timeline_seconds(&media))
                    .unwrap_or_else(&*playhead_seconds);
                sync_editor_preview_audio(timeline, playing(), true);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not update track audio.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}
