use super::*;

pub(super) async fn load_editor_recording(path: String) -> Result<EditorSessionInfo, String> {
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
    if name == current_name {
        project_name.set(current_name);
        return;
    }
    busy.set(true);
    spawn(async move {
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
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation }).unwrap();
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
        let args = serde_wasm_bindgen::to_value(&EditorCreateElementArgs {
            kind,
            timeline_start_ticks,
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
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let operation = EditOperation::SetTrackMuted { track_id, muted };
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation }).unwrap();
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
    if busy() {
        dragging.set(None);
        return;
    }
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs { operation }).unwrap();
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
