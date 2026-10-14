use super::*;
use automatic_captions::caption_call;

#[derive(Deserialize)]
struct NarrationStatus {
    state: String,
    error: Option<String>,
    #[serde(default)]
    completed: u64,
    #[serde(default)]
    total: u64,
}
#[component]
pub(super) fn NarrationCreator(
    mut session: Signal<Option<EditorSessionInfo>>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut caption_track = use_signal(|| None::<String>);
    let mut completed = use_signal(|| 0u64);
    let mut total = use_signal(|| 0u64);
    let mut request = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut error = use_signal(String::new);
    let mut epoch = use_signal(|| 0u64);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let disposal = disposed.clone();
    let cancel = use_callback(move |()| {
        let id = request();
        request.set(String::new());
        busy.set(false);
        epoch.set(epoch().wrapping_add(1));
        if !id.is_empty() {
            spawn(async move {
                let _ = caption_call::<serde_json::Value>(
                    "cancel_editor_narration",
                    serde_json::json!({"requestId":id}),
                )
                .await;
            });
        }
    });
    use_effect(move || {
        let show = open();
        let _ = document::eval(&format!(
            "requestAnimationFrame(()=>{{const d=document.getElementById('create-voice-dialog');if(d){{if({show}&&!d.open)d.showModal();else if(!{show}&&d.open)d.close();}}}});"
        ));
    });
    use_effect(move || {
        let revision = session
            .read()
            .as_ref()
            .and_then(|s| s.edit_revision.clone());
        if revision != *owner.peek() && !request.peek().is_empty() && !*applying.peek() {
            cancel.call(());
            error.set("The project changed. Please create the voice again.".into());
        }
    });
    use_drop(move || {
        disposal.set(true);
        let id = request.peek().clone();
        if !id.is_empty() {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = caption_call::<serde_json::Value>(
                    "cancel_editor_narration",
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
                    let next = caption_call::<NarrationStatus>(
                        "get_editor_narration_status",
                        serde_json::json!({"requestId":id}),
                    )
                    .await;
                    if disposed.get() {
                        break;
                    }
                    if request.peek().as_str() != id {
                        continue;
                    }
                    if let Ok(next) = &next {
                        completed.set(next.completed);
                        total.set(next.total);
                    }
                    match next {
                        Ok(next) if next.state == "ready" => {
                            busy.set(false);
                            applying.set(true);
                            let result = caption_call::<EditorEditResult>(
                                "apply_editor_narration",
                                serde_json::json!({"requestId":id}),
                            )
                            .await;
                            if disposed.get() {
                                break;
                            }
                            match result {
                                Ok(result) => {
                                    can_undo.set(result.can_undo);
                                    can_redo.set(result.can_redo);
                                    if let Ok(Some(active)) =
                                        serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                                            invoke("get_editor_session", JsValue::UNDEFINED).await,
                                        )
                                    {
                                        session.set(Some(active));
                                    }
                                    request.set(String::new());
                                    open.set(false);
                                }
                                Err(message) => error.set(message),
                            }
                            applying.set(false);
                        }
                        Ok(next) if next.state == "failed" => {
                            busy.set(false);
                            error.set(next.error.unwrap_or_else(|| {
                                "Voice creation failed. Please try again.".into()
                            }));
                        }
                        Err(message) => {
                            busy.set(false);
                            error.set(message);
                        }
                        _ => {}
                    }
                }
                sleep_ms(400).await;
            }
        }
    });
    rsx! {
        button {class:"editor-caption-generate",onclick:move |_|{
            if !pro_ui().access().ai_editing {request_pro("Voice creation requires Pro.");return;}
            if let Some(transcript)=session.read().as_ref().and_then(|s|s.project.transcripts.first()).filter(|t|!t.segments.is_empty()) {
                caption_track.set(Some(transcript.id.clone()));
                text.set(transcript.segments.iter().map(|s|s.text()).collect::<Vec<_>>().join("\n"));
            } else {caption_track.set(None);}
            error.set(String::new());open.set(true);
        },Volume2 {size:16},span {"Create voiceover"},span {class:"editor-pro-badge","Pro"}}
        AppDialog {id:"create-voice-dialog",title:"Create voiceover",close_disabled:applying(),
            on_close:move |_|{cancel.call(());open.set(false);},
            div {class:"app-dialog-body editor-tools-body",
                label {if caption_track().is_some() {"Caption text"}else{"Text to read"},
                    textarea {class:"app-text-field",aria_label:"Voiceover text",rows:"6",maxlength:"4000",value:"{text}",readonly:caption_track().is_some(),disabled:busy()||applying(),placeholder:"Write what you want the voice to say…",oninput:move |event|text.set(event.value())}}
                button {class:"secondary compact",disabled:busy()||applying()||!session.read().as_ref().is_some_and(|s|!s.project.transcripts.is_empty()),
                    onclick:move |_|{
                        if let Some(active)=session.read().as_ref() {
                            if let Some(transcript)=active.project.transcripts.first() {
                                caption_track.set(Some(transcript.id.clone()));
                                text.set(transcript.segments.iter().map(|s|s.text()).collect::<Vec<_>>().join("\n"));
                                error.set(String::new());
                            }
                        }
                    },"Use captions"}
                if caption_track().is_some() {
                    button {class:"secondary compact",disabled:busy()||applying(),onclick:move |_|{caption_track.set(None);text.set(String::new());},"Write text instead"}
                    p {class:"editor-panel-hint","English voice · Matches caption timing"}
                    p {class:"editor-panel-hint","Edit the words on the caption track."}
                } else {p {class:"editor-panel-hint","English voice · Added at the playhead"}}
                if busy() {p {role:"status",if caption_track().is_some() && total()>0 {"Creating voice… {completed} / {total}"}else{"Creating your voice…"}}}
                if applying() {p {role:"status","Adding voiceover…"}}
                if !error().is_empty() {p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {
                button {class:"secondary compact",disabled:applying(),onclick:move |_|{cancel.call(());open.set(false);},"Cancel"}
                button {class:"app-primary-action",disabled:busy()||applying()||text().trim().is_empty(),onclick:move |_|{
                    let Some(active)=session.read().as_ref().cloned() else {return;};
                    let Some(revision)=active.edit_revision else {return;};
                    let start=if caption_track().is_some(){0}else{(playhead_seconds().max(0.0)*f64::from(active.project.timebase.ticks_per_second)).round() as u64};
                    owner.set(Some(revision.clone()));busy.set(true);error.set(String::new());
                    let started=epoch();
                    let caption_id=caption_track();
                    let voice_text=if caption_id.is_some(){String::new()}else{text()};
                    spawn(async move{
                        let result=caption_call::<String>("begin_editor_narration",serde_json::json!({"text":voice_text,"startTicks":start,"captionTrackId":caption_id,"expectedRevision":revision})).await;
                        match result {
                            Ok(id) if epoch.try_read().ok().is_some_and(|e|*e==started)&&open.try_read().ok().is_some_and(|o|*o)=>request.set(id),
                            Ok(id)=>{let _=caption_call::<serde_json::Value>("cancel_editor_narration",serde_json::json!({"requestId":id})).await;},
                            Err(message) if epoch.try_read().ok().is_some_and(|e|*e==started)=>{busy.set(false);error.set(message);},
                            _=>{}
                        }
                    });
                },"Create voice"}
            }
        }
    }
}
