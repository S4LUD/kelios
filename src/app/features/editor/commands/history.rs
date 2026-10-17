use super::*;

pub(crate) async fn refresh_editor_history_state(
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

pub(crate) fn submit_editor_history_action(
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

pub(crate) struct EditorHistoryRestoreSignals {
    pub session: Signal<Option<EditorSessionInfo>>,
    pub busy: Signal<bool>,
    pub error: Signal<String>,
    pub can_undo: Signal<bool>,
    pub can_redo: Signal<bool>,
    pub selected_clip: Signal<String>,
}

pub(crate) fn submit_editor_history_restore(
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
