use super::*;

#[derive(Deserialize)]
struct CreatedProjectResponse {ok:bool,data:Option<String>,error:Option<String>}

pub(crate) async fn create_blank_project() -> Result<String,String> {
    let _transaction=wait_for_editor_edits().await;
    match serde_wasm_bindgen::from_value::<CreatedProjectResponse>(
        invoke("create_editor_project",JsValue::UNDEFINED).await) {
        Ok(CreatedProjectResponse {ok:true,data:Some(path),..})=>Ok(path),
        Ok(response)=>Err(response.error.unwrap_or_else(||"Could not create the project.".into())),
        Err(_)=>Err("The project could not be confirmed. Refresh Projects before trying again.".into()),
    }
}

pub(crate) async fn load_editor_recording(path: String) -> Result<EditorSessionInfo, String> {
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

pub(crate) async fn delete_editor_recording_path(path: String) -> Result<(), String> {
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

pub(crate) fn submit_editor_transcript_import(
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
            Ok(response) if response.error.as_deref() == Some("transcript import was canceled") => {
            }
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

pub(crate) fn submit_editor_asset_import(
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
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| format!("Could not import {kind}.")),
            ),
            Err(_) => error.set(String::from("Unexpected media import response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

pub(crate) fn submit_editor_element_create(
    kind: String,
    timeline_start_ticks: u64,
    text: Option<String>,
    clip_id: Option<String>,
    font_family: Option<String>,
    text_size_percent: Option<u16>,
    text_style: Option<kelios_project::ElementTextStyle>,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if busy() {
        return;
    }
    let Some(owner)=session.peek().as_ref().and_then(|active|active.edit_revision.as_ref().map(|revision|(active.output_path.clone(),revision.session_id.clone()))) else{return;};
    busy.set(true);
    error.set(String::new());
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let expected_revision=session.peek().as_ref().filter(|active|active.output_path==owner.0 && active.edit_revision.as_ref().is_some_and(|revision|revision.session_id==owner.1)).and_then(|active|active.edit_revision.clone());
        let Some(expected_revision)=expected_revision else {if let Ok(mut value)=busy.try_write(){*value=false;}return;};
        let args = serde_wasm_bindgen::to_value(&EditorCreateElementArgs {
            expected_revision,
            kind,
            timeline_start_ticks,
            text,
            clip_id,
            font_family,
            text_size_percent,
            text_style,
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
