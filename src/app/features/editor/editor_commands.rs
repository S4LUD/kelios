use super::*;

#[derive(Clone)]
struct QueuedEditorEdit {
    operation: EditOperation,
    output_path: String,
    session_id: Option<String>,
    dragging: Option<Signal<Option<TimelineClipDrag>>>,
}

#[derive(Clone, Copy)]
struct EditorMutationQueue {
    pending: Signal<std::collections::VecDeque<QueuedEditorEdit>>,
    active: Signal<bool>,
    paused: Signal<bool>,
    revision: Signal<u64>,
}

/// Persistence is serialized internally, not exposed as a disabled/loading
/// state on every editor control. Navigation and ordinary clicks remain usable.
pub(super) fn use_editor_mutation_queue(
    mut session: Signal<Option<EditorSessionInfo>>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    mut playing: Signal<bool>,
    mut playhead_seconds: Signal<f64>,
) {
    let mut pending = use_signal(std::collections::VecDeque::<QueuedEditorEdit>::new);
    let mut active = use_signal(|| false);
    let paused = use_signal(|| false);
    let revision = use_signal(|| 0_u64);
    use_context_provider(|| EditorMutationQueue { pending, active, paused, revision });
    use_future(move || async move {
        loop {
            if paused() || pending.read().is_empty() {
                sleep_ms(16).await;
                continue;
            }
            let Some(request) = pending.write().pop_front() else { continue; };
            if !session.read().as_ref().is_some_and(|current| current.output_path == request.output_path
                && current.native_session_id() == request.session_id) {
                if let Some(mut dragging) = request.dragging { dragging.set(None); }
                error.set(String::from("The project changed before this edit could be saved."));
                continue;
            }
            active.set(true);
            let changes_timing = request.operation.changes_timeline_extent();
            let changes_audio = matches!(request.operation, EditOperation::SetTrackMuted { .. });
            let args = serde_wasm_bindgen::to_value(&EditorEditArgs {
                operation: request.operation,
                expected_output_path: Some(request.output_path.clone()),
                expected_session_id: request.session_id.clone(),
            }).unwrap();
            match serde_wasm_bindgen::from_value::<EditorEditResp>(invoke("apply_editor_edit", args).await) {
                Ok(EditorEditResp { ok: true, data: Some(result), .. }) => {
                    if session.read().as_ref().is_some_and(|current| current.output_path == request.output_path) {
                        let resume = changes_timing && playing();
                        // Pausing snapshots the live media clock into the playhead.
                        // During audio-led playback the signal may still hold the
                        // last seek position, so capture it before retiming.
                        if resume { toggle_editor_preview(playing, playhead_seconds); }
                        let current = playhead_seconds();
                        let target = if changes_timing {
                            session.read().as_ref().map(|current_session| playhead_after_timeline_change(&current_session.project, &result.project, current)).unwrap_or(current)
                        } else { current.clamp(0.0, result.project.duration_seconds()) };
                        let updated_duration = result.project.duration_seconds();
                        if let Some(current_session) = session.write().as_mut() { current_session.project = result.project; }
                        can_undo.set(result.can_undo);
                        can_redo.set(result.can_redo);
                        if changes_timing {
                            playhead_seconds.set(target);
                            next_animation_frame().await;
                            seek_editor_media_to_timeline(target, false);
                            if resume && target < updated_duration {
                                playing.set(true);
                                if let Some(camera) = editor_preview_camera() { let _ = camera.set_attribute("data-playback-enabled", "true"); }
                                seek_editor_media_to_timeline(target, true);
                                if let Some(media) = editor_preview_media() { let _ = media.play(); }
                            }
                        }
                        if changes_audio {
                            next_animation_frame().await;
                            let timeline = editor_preview_media()
                                .map(|media| editor_media_timeline_seconds(&media))
                                .unwrap_or_else(&*playhead_seconds);
                            sync_editor_preview_audio(timeline, playing(), true);
                        }
                    }
                }
                Ok(response) => error.set(response.error.unwrap_or_else(|| String::from("Could not apply the edit."))),
                Err(_) => error.set(String::from("Unexpected editor response.")),
            }
            if let Some(mut dragging) = request.dragging { dragging.set(None); }
            active.set(false);
        }
    });
}

fn queue_editor_edit(operation: EditOperation, session: Signal<Option<EditorSessionInfo>>) -> bool {
    let Some(mut queue) = try_consume_context::<EditorMutationQueue>() else { return false; };
    if let Some(current) = session.read().as_ref() {
        let next_revision = (queue.revision)().wrapping_add(1);
        queue.revision.set(next_revision);
        queue.pending.write().push_back(QueuedEditorEdit { operation, output_path: current.output_path.clone(), session_id: current.native_session_id(), dragging: None });
    } else {
        return false;
    }
    true
}

pub(super) fn editor_idle_revision() -> Option<u64> {
    let queue = try_consume_context::<EditorMutationQueue>()?;
    (!(queue.active)() && !(queue.paused)() && queue.pending.read().is_empty())
        .then(|| (queue.revision)())
}

pub(super) fn editor_edits_pending() -> bool {
    try_consume_context::<EditorMutationQueue>().is_some_and(|queue|
        (queue.active)() || (queue.paused)() || !queue.pending.read().is_empty())
}

// Imports/history replacement wait for the in-flight write without locking
// unrelated ordinary controls or dropping the actions queued behind them.
pub(super) struct EditorTransactionGuard(Option<EditorMutationQueue>);

impl Drop for EditorTransactionGuard {
    fn drop(&mut self) {
        if let Some(mut queue) = self.0 { queue.paused.set(false); }
    }
}

pub(super) async fn flush_editor_edits() {
    drop(wait_for_editor_edits().await);
}

pub(super) async fn wait_for_editor_edits() -> EditorTransactionGuard {
    let Some(mut queue) = try_consume_context::<EditorMutationQueue>() else {
        return EditorTransactionGuard(None);
    };
    while (queue.paused)() || (queue.active)() || !queue.pending.read().is_empty() {
        sleep_ms(16).await;
    }
    queue.paused.set(true);
    let next_revision = (queue.revision)().wrapping_add(1);
    queue.revision.set(next_revision);
    EditorTransactionGuard(Some(queue))
}

pub(super) async fn load_editor_recording(path: String) -> Result<EditorSessionInfo, String> {
    let _transaction = wait_for_editor_edits().await;
    let args = serde_wasm_bindgen::to_value(&PathArgs { path })
        .map_err(|_| String::from("Could not prepare the project path."))?;
    match serde_wasm_bindgen::from_value::<Ack>(invoke("open_editor_recording", args).await) {
        Ok(response) if response.ok => {}
        Ok(response) => {
            return Err(response
                .error
                .unwrap_or_else(|| String::from("Could not open recording.")));
        }
        Err(_) => return Err(String::from("Unexpected editor response.")),
    }

    serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
        invoke("get_editor_session", JsValue::UNDEFINED).await,
    )
    .ok()
    .flatten()
    .ok_or_else(|| String::from("The project opened but its timeline could not be loaded."))
}

pub(super) async fn delete_editor_recording_path(path: String) -> Result<(), String> {
    let _transaction = wait_for_editor_edits().await;
    let args = serde_wasm_bindgen::to_value(&PathArgs { path })
        .map_err(|_| String::from("Could not prepare the recording path."))?;
    match serde_wasm_bindgen::from_value::<Ack>(invoke("delete_editor_recording", args).await) {
        Ok(response) if response.ok => Ok(()),
        Ok(response) => Err(response
            .error
            .unwrap_or_else(|| String::from("Could not delete the recording."))),
        Err(_) => Err(String::from("Unexpected recording deletion response.")),
    }
}

pub(super) struct EditorRenameSignals {
    pub project_name: Signal<String>,
    pub session: Signal<Option<EditorSessionInfo>>,
    pub recordings: Signal<Vec<EditorRecordingEntry>>,
    pub busy: Signal<bool>,
    pub error: Signal<String>,
    pub can_undo: Signal<bool>,
    pub can_redo: Signal<bool>,
}

fn editor_rename_needed(name: &str, current_name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name != current_name
}

pub(super) fn submit_editor_rename(name: String, signals: EditorRenameSignals) {
    let EditorRenameSignals {
        mut project_name,
        mut session,
        mut recordings,
        mut busy,
        mut error,
        mut can_undo,
        mut can_redo,
    } = signals;
    if busy() {
        return;
    }
    let name = name.trim().to_owned();
    let current_name = session
        .read()
        .as_ref()
        .map(|current| current.project.project_id.clone())
        .unwrap_or_default();
    // Leaving an empty draft cancels the rename. Never send an invalid empty
    // name to the backend, or rename just because the input lost focus.
    if !editor_rename_needed(&name, &current_name) {
        project_name.set(current_name);
        return;
    }
    busy.set(true);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = match serde_wasm_bindgen::to_value(&EditorRenameArgs { name }) {
            Ok(args) => args,
            Err(_) => {
                project_name.set(current_name);
                error.set(String::from("Could not prepare the new project name."));
                busy.set(false);
                return;
            }
        };
        match serde_wasm_bindgen::from_value::<EditorRenameResp>(
            invoke("rename_editor_project", args).await,
        ) {
            Ok(EditorRenameResp {
                ok: true,
                data: Some(next),
                ..
            }) => {
                project_name.set(next.project.project_id.clone());
                // Renaming changes the path, not the editing target. Preserve
                // actions made while that transaction was finishing.
                if let Some(mut queue) = try_consume_context::<EditorMutationQueue>() {
                    let previous_path = session.read().as_ref().map(|current| current.output_path.clone());
                    for request in queue.pending.write().iter_mut() {
                        if previous_path.as_ref() == Some(&request.output_path) {
                            request.output_path = next.output_path.clone();
                        }
                    }
                }
                session.set(Some(next));
                can_undo.set(false);
                can_redo.set(false);
                error.set(String::new());
                if let Ok(EditorRecordingListResp {
                    ok: true,
                    data: Some(entries),
                    ..
                }) = serde_wasm_bindgen::from_value::<EditorRecordingListResp>(
                    invoke("list_editor_recordings", JsValue::UNDEFINED).await,
                ) {
                    recordings.set(entries);
                }
            }
            Ok(response) => {
                project_name.set(current_name);
                error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not rename the project.")),
                );
            }
            Err(_) => {
                project_name.set(current_name);
                error.set(String::from("Unexpected project rename response."));
            }
        }
        busy.set(false);
    });
}

pub(super) fn submit_editor_edit(
    operation: EditOperation,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if queue_editor_edit(operation.clone(), session) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session.read().as_ref().map(|active| active.output_path.clone());
    let expected_session_id = session.read().as_ref().and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation, expected_output_path, expected_session_id }).unwrap();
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
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not apply the edit.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}


fn playhead_after_timeline_change(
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
    let source_tick = previous_clip.source_start_ticks.saturating_add(previous_clip.source_offset_at(within_clip));
    let source_offset = source_tick.saturating_sub(updated_clip.source_start_ticks).min(updated_clip.source_duration_ticks());
    let mapped = updated_clip
        .timeline_start_ticks
        .saturating_add(updated_clip.timeline_offset_at(source_offset))
        .saturating_add(old_offset.saturating_sub(previous_clip.duration_ticks))
        .min(updated.duration_ticks);
    mapped as f64 / f64::from(updated.timebase.ticks_per_second.max(1))
}

pub(super) fn submit_editor_track_speed_edit(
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
    if queue_editor_edit(EditOperation::SetTrackSpeed { track_id: track_id.clone(), speed_milli }, session) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session.read().as_ref().map(|active| active.output_path.clone());
    let expected_session_id = session.read().as_ref().and_then(EditorSessionInfo::native_session_id);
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

pub(super) fn submit_editor_transcript_import(
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("import_editor_transcript", JsValue::UNDEFINED).await,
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
            }
            Ok(response)
                if response.error.as_deref() == Some("transcript import was canceled") => {}
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not import the transcript.")),
            ),
            Err(_) => error.set(String::from("Unexpected transcript import response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(super) fn submit_editor_asset_import(
    kind: &'static str,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorImportAssetsArgs {
            kind: String::from(kind),
        })
        .unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("import_editor_assets", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Ok(Some(next)) = serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                    invoke("get_editor_session", JsValue::UNDEFINED).await,
                ) {
                    session.set(Some(next));
                } else if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) if response.error.as_deref() == Some("media import was canceled") => {}
            Ok(response) => error.set(response.error.unwrap_or_else(|| {
                format!("Could not import {kind}.")
            })),
            Err(_) => error.set(String::from("Unexpected media import response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(super) fn submit_editor_element_create(
    kind: String,
    timeline_start_ticks: u64,
    text: Option<String>,
    clip_id: Option<String>,
    font_family: Option<String>,
    text_size_percent: Option<u16>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorCreateElementArgs {
            kind,
            timeline_start_ticks,
            text,
            clip_id,
            font_family,
            text_size_percent,
        })
        .unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("create_editor_element", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Ok(Some(next)) = serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                    invoke("get_editor_session", JsValue::UNDEFINED).await,
                ) {
                    session.set(Some(next));
                } else if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not add the element.")),
            ),
            Err(_) => error.set(String::from("Unexpected element response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(super) struct EditorTrackMuteSignals {
    pub session: Signal<Option<EditorSessionInfo>>,
    pub busy: Signal<bool>,
    pub error: Signal<String>,
    pub can_undo: Signal<bool>,
    pub can_redo: Signal<bool>,
    pub playing: Signal<bool>,
    pub playhead_seconds: Signal<f64>,
}

pub(super) fn submit_editor_track_mute(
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
    if queue_editor_edit(EditOperation::SetTrackMuted { track_id: track_id.clone(), muted }, session) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session.read().as_ref().map(|active| active.output_path.clone());
    let expected_session_id = session.read().as_ref().and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let operation = EditOperation::SetTrackMuted { track_id, muted };
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation, expected_output_path, expected_session_id }).unwrap();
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

pub(super) fn submit_editor_drag_edit(
    operation: EditOperation,
    mut dragging: Signal<Option<TimelineClipDrag>>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if let Some(mut queue) = try_consume_context::<EditorMutationQueue>() {
        if let Some(current) = session.read().as_ref() {
            let next_revision = (queue.revision)().wrapping_add(1);
            queue.revision.set(next_revision);
            queue.pending.write().push_back(QueuedEditorEdit {
                operation,
                output_path: current.output_path.clone(),
                session_id: current.native_session_id(),
                dragging: Some(dragging),
            });
            error.set(String::new());
        } else {
            dragging.set(None);
        }
        return;
    }
    if busy() {
        dragging.set(None);
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session.read().as_ref().map(|active| active.output_path.clone());
    let expected_session_id = session.read().as_ref().and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation, expected_output_path, expected_session_id }).unwrap();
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
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not move the clip.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        // Clear the visual drop state only after the confirmed project has
        // replaced the old one, preventing an old-position frame on release.
        dragging.set(None);
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(super) async fn refresh_editor_history_state(
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if let Ok(history) = serde_wasm_bindgen::from_value::<EditorHistoryState>(
        invoke("get_editor_history_state", JsValue::UNDEFINED).await,
    ) {
        can_undo.set(history.can_undo);
        can_redo.set(history.can_redo);
    }
}

pub(super) fn submit_editor_history_action(
    command: &'static str,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    mut selected_clip: Signal<String>,
) {
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke(command, JsValue::UNDEFINED).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                let selected_exists = result.project.tracks.iter().any(|track| {
                    track
                        .clips
                        .iter()
                        .any(|clip| clip.id == *selected_clip.read())
                });
                if !selected_exists {
                    selected_clip.set(String::new());
                }
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(response.error.unwrap_or_else(|| {
                format!(
                    "Could not {} the edit.",
                    command.trim_end_matches("_editor_edit")
                )
            })),
            Err(_) => error.set(String::from("Unexpected editor history response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(super) struct EditorHistoryRestoreSignals {
    pub session: Signal<Option<EditorSessionInfo>>,
    pub busy: Signal<bool>,
    pub error: Signal<String>,
    pub can_undo: Signal<bool>,
    pub can_redo: Signal<bool>,
    pub selected_clip: Signal<String>,
}

pub(super) fn submit_editor_history_restore(
    undo: bool,
    steps: usize,
    signals: EditorHistoryRestoreSignals,
) {
    let EditorHistoryRestoreSignals {
        mut session,
        mut busy,
        mut error,
        mut can_undo,
        mut can_redo,
        mut selected_clip,
    } = signals;
    if busy() || steps == 0 {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorHistoryRestoreArgs { undo, steps }).unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("restore_editor_history_steps", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                let selected_exists = result.project.tracks.iter().any(|track| {
                    track
                        .clips
                        .iter()
                        .any(|clip| clip.id == *selected_clip.read())
                });
                if !selected_exists {
                    selected_clip.set(String::new());
                }
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not restore that history point.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor history response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

#[cfg(test)]
mod speed_playhead_tests {
    use super::*;

    #[test]
    fn cuts_keep_playhead_on_surviving_source_or_clamp_to_new_end() {
        let mut original = ProjectManifest::new("cut-playhead", 4.0, 30);
        original.add_recording_track(TrackKind::Screen, "source.mp4");
        original.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 2_000_000 }).unwrap();
        let mut edited = original.clone();
        edited.apply_edit(EditOperation::DeleteClip { clip_id: "clip-screen".into() }).unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &edited, 3.0), 1.0);
        assert_eq!(playhead_after_timeline_change(&original, &edited, 4.0), 2.0);
        let mut trimmed = original.clone();
        let clip_id = trimmed.tracks[0].clips[1].id.clone();
        trimmed.apply_edit(EditOperation::TrimStart { clip_id, delta_ticks: 500_000 }).unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &trimmed, 3.0), 3.0);
    }

    #[test]
    fn focus_blur_empty_or_unchanged_names_never_request_a_rename() {
        for draft in ["", "   ", "kelios-recording", "  kelios-recording  "] {
            assert!(!editor_rename_needed(draft, "kelios-recording"));
        }
        assert!(editor_rename_needed("My demo", "kelios-recording"));
    }

    #[test]
    fn speed_change_keeps_the_same_source_frame_across_split_clips() {
        let mut original = ProjectManifest::new("speed-playhead", 4.0, 30);
        original.add_recording_track(TrackKind::Screen, "source.mp4");
        original
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 2_000_000,
            })
            .unwrap();
        let track_id = original.tracks[0].id.clone();
        let mut faster = original.clone();
        faster
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: track_id.clone(),
                speed_milli: 2_000,
            })
            .unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &faster, 1.5), 0.75);
        assert_eq!(playhead_after_timeline_change(&original, &faster, 3.0), 1.5);
        let mut slower = original.clone();
        slower
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id,
                speed_milli: 500,
            })
            .unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &slower, 3.0), 6.0);
    }
}
