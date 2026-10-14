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
    let transcript = session
        .read()
        .as_ref()
        .and_then(|active| {
            active
                .project
                .transcripts
                .iter()
                .find(|track| caption_track().as_deref() == Some(track.id.as_str()))
        })
        .cloned();
    let has_captions = session.read().as_ref().is_some_and(|active| {
        active
            .project
            .transcripts
            .iter()
            .any(|track| !track.segments.is_empty())
    });
    let ticks = session.read().as_ref().map_or(1.0, |active| {
        f64::from(active.project.timebase.ticks_per_second.max(1))
    });
    let ready = if caption_track().is_some() {
        transcript
            .as_ref()
            .is_some_and(|track| !track.segments.is_empty())
    } else {
        !text().trim().is_empty()
    };
    rsx! {
        button {class:"editor-caption-generate",onclick:move |_|{
            if !pro_ui().access().ai_editing {request_pro("Voice creation requires Pro.");return;}
            if let Some(transcript)=session.read().as_ref().and_then(|s|s.project.transcripts.iter().find(|t|!t.segments.is_empty())) {
                caption_track.set(Some(transcript.id.clone()));
            } else {caption_track.set(None);}
            error.set(String::new());open.set(true);
        },Volume2 {size:16},span {"Create voiceover"},span {class:"editor-pro-badge","Pro"}}
        AppDialog {id:"create-voice-dialog",title:"Create voiceover",close_disabled:applying(),
            on_close:move |_|{cancel.call(());open.set(false);},
            div {class:"app-dialog-body editor-tools-body voiceover-body",
                div {class:"voiceover-intro",
                    span {class:"voiceover-icon",aria_hidden:"true",AudioLines {size:23,stroke_width:2}}
                    div {h3 {"English narrator"} p {"Create a voiceover on your device."}}
                }
                div {class:"segmented app-choice-switch voiceover-source-switch",role:"group",aria_label:"Voiceover source",
                button {class:if caption_track().is_some(){"seg active"}else{"seg"},aria_pressed:caption_track().is_some(),disabled:busy()||applying()||!has_captions,
                    onclick:move |_|{
                        if let Some(active)=session.read().as_ref() {
                            if let Some(transcript)=active.project.transcripts.iter().find(|t|!t.segments.is_empty()) {
                                caption_track.set(Some(transcript.id.clone()));
                                error.set(String::new());
                            }
                        }
                    },Captions {size:16},"Use captions"}
                button {class:if caption_track().is_none(){"seg active"}else{"seg"},aria_pressed:caption_track().is_none(),disabled:busy()||applying(),
                    onclick:move |_|{caption_track.set(None);error.set(String::new());},"Write text instead"}
                }
                if caption_track().is_some() {
                    if let Some(transcript)=transcript {
                        div {class:"voiceover-preview-heading",span {"Caption preview"} span {"{transcript.segments.len()} clips · Matches caption timing"}}
                        div {class:"voiceover-caption-preview",role:"region",aria_label:"Timed caption preview",tabindex:"0",
                            for segment in transcript.segments.iter().take(50) {
                                div {class:"voiceover-caption-row",key:"{segment.id}",
                                    span {class:"voiceover-caption-time",title:"Caption start and end", "{fmt_timeline_time(segment.start_ticks as f64/ticks,true)} – {fmt_timeline_time(segment.end_ticks as f64/ticks,true)}"}
                                    p {"{segment.text()}"}
                                }
                            }
                            if transcript.segments.len()>50 {p {class:"voiceover-note","Showing the first 50 clips. All captions will be used."}}
                        }
                    }
                    p {class:"voiceover-note","Words and pauses follow your captions. Edit them on the timeline before creating the voice."}
                } else {
                    label {class:"voiceover-script-label","Your script",
                        textarea {class:"app-text-field",aria_label:"Voiceover text",rows:"5",maxlength:"4000",value:"{text}",disabled:busy()||applying(),placeholder:"What would you like the narrator to say?",oninput:move |event|text.set(event.value())}}
                    div {class:"voiceover-script-meta",span {"Starts at {fmt_timeline_time(playhead_seconds(),true)}"} span {"{text().chars().count()} / 4,000"}}
                }
                if busy() {div {class:"voiceover-progress",role:"status",aria_live:"polite",
                    p {if caption_track().is_some() && total()>0 {"Creating voice… {completed} / {total}"}else{"Preparing your voiceover…"}}
                    if total()>0 {progress {max:"{total}",value:"{completed().min(total())}",aria_label:"Voiceover creation progress"}}
                }}
                if applying() {p {role:"status","Adding voiceover…"}}
                if !error().is_empty() {p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {
                button {class:"secondary compact",disabled:applying(),onclick:move |_|{cancel.call(());open.set(false);},"Cancel"}
                button {class:"app-primary-action",disabled:busy()||applying()||!ready,onclick:move |_|{
                    let Some(active)=session.read().as_ref().cloned() else {return;};
                    let Some(revision)=active.edit_revision else {return;};
                    let start=if caption_track().is_some(){0}else{(playhead_seconds().max(0.0)*f64::from(active.project.timebase.ticks_per_second)).round() as u64};
                    owner.set(Some(revision.clone()));busy.set(true);error.set(String::new());
                    completed.set(0);total.set(0);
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
                },if busy()||applying(){"Creating…"}else{"Create voiceover"}}
            }
        }
    }
}
