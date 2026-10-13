use super::*;

#[derive(Deserialize, Clone, Default)]
struct CaptionStatus {
    state: String,
    completed: u64,
    total: u64,
    error: Option<String>,
    words: usize,
    #[serde(default)]
    preview: Vec<kelios_project::TranscriptSegment>,
}
#[derive(Deserialize)]
struct CaptionResponse<T> {
    ok: bool,
    data: Option<T>,
    error: Option<String>,
}
pub(super) async fn caption_call<T: serde::de::DeserializeOwned>(
    name: &str,
    args: serde_json::Value,
) -> Result<T, String> {
    let args =
        serde_wasm_bindgen::to_value(&args).map_err(|_| "Could not prepare caption settings.")?;
    let reply: CaptionResponse<T> = serde_wasm_bindgen::from_value(invoke(name, args).await)
        .map_err(|_| "Unexpected caption response.")?;
    if reply.ok {
        reply.data.ok_or_else(|| "Empty caption response.".into())
    } else {
        Err(reply
            .error
            .unwrap_or_else(|| "Caption operation failed.".into()))
    }
}
#[component]
pub(super) fn AutomaticCaptions(
    mut session: Signal<Option<EditorSessionInfo>>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut track = use_signal(String::new);
    let mut model = use_signal(String::new);
    let mut approved = use_signal(|| false);
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut request = use_signal(String::new);
    let mut status = use_signal(CaptionStatus::default);
    let mut error = use_signal(String::new);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut epoch = use_signal(|| 0u64);
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let disposal = disposed.clone();
    use_effect(move || {
        let show = open();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const d=document.getElementById('automatic-captions-dialog');if(d){{if({show}&&!d.open)d.showModal();else if(!{show}&&d.open)d.close();}}}});"
        ));
    });
    use_effect(move || {
        let current = session
            .read()
            .as_ref()
            .and_then(|s| s.edit_revision.clone());
        if *owner.peek() != current && !request.peek().is_empty() && !applying.peek().to_owned() {
            let id = request.peek().clone();
            request.set(String::new());
            busy.set(false);
            status.set(Default::default());
            error.set("The project changed. Generate captions again.".into());
            spawn(async move {
                let _ = caption_call::<serde_json::Value>(
                    "cancel_editor_captions",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
    });
    use_drop(move || {
        disposal.set(true);
        let id = request.peek().clone();
        if !id.is_empty() {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = caption_call::<serde_json::Value>(
                    "cancel_editor_captions",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
    });
    use_future(move || {
        let disposed = disposed.clone();
        async move {
            loop {
                if disposed.get() {
                    break;
                }
                if busy() && !request().is_empty() {
                    let id = request();
                    match caption_call::<CaptionStatus>(
                        "get_editor_caption_status",
                        serde_json::json!({"requestId":id}),
                    )
                    .await
                    {
                        Ok(next) if request.peek().as_str() == id && !disposed.get() => {
                            if next.state != "running" {
                                busy.set(false);
                                if let Some(e) = &next.error {
                                    error.set(e.clone());
                                }
                            }
                            status.set(next);
                        }
                        Err(e) if !disposed.get() => {
                            busy.set(false);
                            error.set(e);
                        }
                        _ => {}
                    }
                }
                sleep_ms(400).await;
            }
        }
    });
    let close = use_callback(move |()| {
        let id = request();
        if !id.is_empty() {
            spawn(async move {
                let _ = caption_call::<serde_json::Value>(
                    "cancel_editor_captions",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
        epoch.set(epoch().wrapping_add(1));
        request.set(String::new());
        busy.set(false);
        status.set(Default::default());
        open.set(false);
    });
    let tracks = session
        .read()
        .as_ref()
        .map(|s| {
            s.project
                .tracks
                .iter()
                .filter(|t| {
                    matches!(
                        t.kind,
                        TrackKind::Microphone
                            | TrackKind::SystemAudio
                            | TrackKind::GeneratedVoice
                            | TrackKind::Audio
                            | TrackKind::SoundEffects
                    )
                })
                .map(|t| (t.id.clone(), t.name.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    rsx! {
        button {class:"editor-secondary-action",onclick:move |_|{
            if !pro_ui().access().ai_editing{request_pro("Automatic captions require Pro.");return;}
            if track().is_empty(){if let Some((id,_))=tracks.first(){track.set(id.clone());}}
            approved.set(false);error.set(String::new());open.set(true);
        },"Generate captions · Pro"}
        dialog {id:"automatic-captions-dialog",class:"creator-dialog",oncancel:move |event|{event.prevent_default();if !applying(){close.call(());}},
            header {h2 {"Automatic captions"}button {class:"creator-dialog-close",disabled:applying(),aria_label:"Close",onclick:move |_|close.call(()),"×"}}
            div {class:"creator-dialog-body",
                if status().state!="ready" {
                    label {"Audio track",select {disabled:busy(),value:"{track}",onchange:move|e|track.set(e.value()),
                        option {value:"",disabled:true,"Choose audio"}
                        for (id,name) in session.read().as_ref().map(|s|s.project.tracks.iter().filter(|t|matches!(t.kind,TrackKind::Microphone|TrackKind::SystemAudio|TrackKind::GeneratedVoice|TrackKind::Audio|TrackKind::SoundEffects)).map(|t|(t.id.clone(),t.name.clone())).collect::<Vec<_>>()).unwrap_or_default(){option {value:"{id}","{name}"}}
                    }}
                    label {"Transcription model",input {value:"{model}",disabled:busy(),placeholder:"e.g. whisper-1",oninput:move|e|model.set(e.value())}}
                    p {class:"editor-panel-hint","Uses the provider and key in AI settings. The selected track is uploaded in chunks; provider charges apply. No local transcription engine is installed."}
                    label {class:"creator-consent",input {r#type:"checkbox",checked:approved(),disabled:busy(),onchange:move|e|approved.set(e.checked())},span {"I approve uploading this audio to my selected provider."}}
                }
                if busy(){div {role:"status",class:"creator-progress",progress {value:status().completed,max:status().total.max(1)},span {"Generating… {status().completed} / {status().total} chunks"}}}
                if status().state=="ready" {
                    p {"{status().words} words generated. Review the preview, then apply and correct captions in the editor."}
                    div {class:"creator-caption-preview",for segment in status().preview {
                        p {small {"{segment.start_ticks as f64 / 1_000_000.0:.1}s"}span {"{segment.text()}"}}
                    }}
                    p {class:"editor-panel-hint","Applying replaces the current caption tracks. Your media is unchanged; Undo restores previous captions."}
                }
                if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {
                button {disabled:applying(),onclick:move |_|close.call(()),if busy(){"Cancel generation"}else{"Cancel"}}
                if status().state=="ready" {
                    button {class:"app-primary-action",disabled:applying(),onclick:move |_|{applying.set(true);error.set(String::new());spawn(async move {
                        let result=caption_call::<EditorEditResult>("apply_editor_captions",serde_json::json!({"requestId":request()})).await;
                        if applying.try_read().is_err(){return;}
                        match result {
                            Ok(result)=>{can_undo.set(result.can_undo);can_redo.set(result.can_redo);
                                if let Ok(Some(active))=serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(invoke("get_editor_session",JsValue::UNDEFINED).await){session.set(Some(active));}
                                request.set(String::new());status.set(Default::default());open.set(false);},Err(e)=>error.set(e)
                        }applying.set(false);
                    });},if applying(){"Applying…"}else{"Apply captions"}}
                } else {
                    button {class:"app-primary-action",disabled:busy()||!approved()||model().trim().is_empty()||track().is_empty(),onclick:move |_|{
                        let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};
                        owner.set(Some(revision.clone()));busy.set(true);error.set(String::new());status.set(Default::default());
                        let started_epoch=epoch();
                        spawn(async move{match caption_call::<String>("begin_editor_captions",serde_json::json!({"trackId":track(),"model":model().trim(),"approveCloudAudio":approved(),"expectedRevision":revision})).await {
                            Ok(id) if epoch.try_read().ok().is_some_and(|v|*v==started_epoch) && open.try_read().ok().is_some_and(|v|*v)=>request.set(id),
                            Ok(id)=>{let _=caption_call::<serde_json::Value>("cancel_editor_captions",serde_json::json!({"requestId":id})).await;},
                            Err(e) if epoch.try_read().ok().is_some_and(|v|*v==started_epoch)=>{busy.set(false);error.set(e);},_=>{}
                        }});
                    },if busy(){"Generating…"}else{"Generate"}}
                }
            }
        }
    }
}
