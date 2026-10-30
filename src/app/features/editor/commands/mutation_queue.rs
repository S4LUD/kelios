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
pub(crate) fn use_editor_mutation_queue(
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
    use_context_provider(|| EditorMutationQueue {
        pending,
        active,
        paused,
        revision,
    });
    use_future(move || async move {
        loop {
            if paused() || pending.read().is_empty() {
                sleep_ms(16).await;
                continue;
            }
            let Some(request) = pending.write().pop_front() else {
                continue;
            };
            if !session.read().as_ref().is_some_and(|current| {
                current.output_path == request.output_path
                    && current.native_session_id() == request.session_id
            }) {
                if let Some(mut dragging) = request.dragging {
                    dragging.set(None);
                }
                error.set(String::from(
                    "The project changed before this edit could be saved.",
                ));
                continue;
            }
            active.set(true);
            let changes_timing = request.operation.changes_timeline_extent();
            let changes_audio = matches!(request.operation, EditOperation::SetTrackMuted { .. });
            let args = serde_wasm_bindgen::to_value(&EditorEditArgs {
                operation: request.operation,
                expected_output_path: Some(request.output_path.clone()),
                expected_session_id: request.session_id.clone(),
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
                    if session
                        .read()
                        .as_ref()
                        .is_some_and(|current| current.output_path == request.output_path)
                    {
                        let resume = changes_timing && playing();
                        // Pausing snapshots the live media clock into the playhead.
                        // During audio-led playback the signal may still hold the
                        // last seek position, so capture it before retiming.
                        if resume {
                            toggle_editor_preview(playing, playhead_seconds);
                        }
                        let current = playhead_seconds();
                        let target = if changes_timing {
                            session
                                .read()
                                .as_ref()
                                .map(|current_session| {
                                    playhead_after_timeline_change(
                                        &current_session.project,
                                        &result.project,
                                        current,
                                    )
                                })
                                .unwrap_or(current)
                        } else {
                            current.clamp(0.0, result.project.duration_seconds())
                        };
                        let updated_duration = result.project.duration_seconds();
                        if let Some(current_session) = session.write().as_mut() {
                            current_session.project = result.project;
                        }
                        can_undo.set(result.can_undo);
                        can_redo.set(result.can_redo);
                        if changes_timing {
                            playhead_seconds.set(target);
                            next_animation_frame().await;
                            seek_editor_media_to_timeline(target, false);
                            if resume && target < updated_duration {
                                playing.set(true);
                                if let Some(camera) = editor_preview_camera() {
                                    let _ = camera.set_attribute("data-playback-enabled", "true");
                                }
                                seek_editor_media_to_timeline(target, true);
                                if let Some(media) = editor_preview_media().filter(|_|!editor_timeline_holding()) {
                                    let _ = media.play();
                                }
                            }
                        }
                        if changes_audio {
                            next_animation_frame().await;
                            let timeline = editor_playback_timeline_seconds()
                                .unwrap_or_else(&*playhead_seconds);
                            refresh_editor_preview_audio_mix(timeline, playing());
                        }
                    }
                }
                Ok(response) => error.set(
                    response
                        .error
                        .unwrap_or_else(|| String::from("Could not apply the edit.")),
                ),
                Err(_) => error.set(String::from("Unexpected editor response.")),
            }
            if let Some(mut dragging) = request.dragging {
                dragging.set(None);
            }
            active.set(false);
        }
    });
}

pub(super) fn queue_editor_edit(
    operation: EditOperation,
    session: Signal<Option<EditorSessionInfo>>,
) -> bool {
    let Some(mut queue) = try_consume_context::<EditorMutationQueue>() else {
        return false;
    };
    if let Some(current) = session.read().as_ref() {
        let next_revision = (queue.revision)().wrapping_add(1);
        queue.revision.set(next_revision);
        queue.pending.write().push_back(QueuedEditorEdit {
            operation,
            output_path: current.output_path.clone(),
            session_id: current.native_session_id(),
            dragging: None,
        });
    } else {
        return false;
    }
    true
}

pub(crate) fn editor_idle_revision() -> Option<u64> {
    let queue = try_consume_context::<EditorMutationQueue>()?;
    (!(queue.active)() && !(queue.paused)() && queue.pending.read().is_empty())
        .then(|| (queue.revision)())
}

pub(crate) fn editor_edits_pending() -> bool {
    try_consume_context::<EditorMutationQueue>().is_some_and(|queue| {
        (queue.active)() || (queue.paused)() || !queue.pending.read().is_empty()
    })
}

pub(crate) fn rebind_renamed_project(from:&str,to:&str,session_id:Option<String>) {
    if let Some(mut queue)=try_consume_context::<EditorMutationQueue>() {
        for request in queue.pending.write().iter_mut() {
            if request.output_path==from&&request.session_id==session_id {request.output_path=to.to_owned();}
        }
    }
}

// Imports/history replacement wait for the in-flight write without locking
// unrelated ordinary controls or dropping the actions queued behind them.
pub(crate) struct EditorTransactionGuard(Option<EditorMutationQueue>);

impl Drop for EditorTransactionGuard {
    fn drop(&mut self) {
        if let Some(mut queue) = self.0 {
            queue.paused.set(false);
        }
    }
}

pub(crate) async fn flush_editor_edits() {
    drop(wait_for_editor_edits().await);
}

pub(crate) async fn wait_for_editor_edits() -> EditorTransactionGuard {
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

pub(crate) fn submit_editor_drag_edit(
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
