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
        serde_wasm_bindgen::to_value(&args).map_err(|_| "Could not prepare this action.")?;
    let reply: CaptionResponse<T> = serde_wasm_bindgen::from_value(invoke(name, args).await)
        .map_err(|_| "Could not read the app's response. Please try again.")?;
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
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut request = use_signal(String::new);
    let mut status = use_signal(CaptionStatus::default);
    let mut error = use_signal(String::new);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut epoch = use_signal(|| 0u64);
    let mut pack_ready=use_signal(||false);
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
    let ticks=session.read().as_ref().map_or(1.0,|active|f64::from(active.project.timebase.ticks_per_second.max(1)));
    rsx! {
        button {class:"editor-caption-generate",onclick:move |_|{
            if !pro_ui().access().ai_editing{request_pro("Automatic captions require Pro.");return;}
            if track().is_empty(){
                let mic=session.read().as_ref().and_then(|active|active.project.tracks.iter().find(|t|t.kind==TrackKind::Microphone&&!t.clips.is_empty()).map(|t|t.id.clone()));
                if let Some(id)=mic.or_else(||tracks.first().map(|(id,_)|id.clone())) {track.set(id);}
            }
            error.set(String::new());open.set(true);
        },Captions {size:16,stroke_width:2} span {"Generate captions"} span {class:"editor-pro-badge","Pro"}}
        AppDialog {id:"automatic-captions-dialog",title:"Automatic captions",close_disabled:applying(),on_close:close,
            div {class:"app-dialog-body automatic-captions-body",
                super::narration_creator::offline_pack_controls::OfflinePackControl {pack_id:"captions",enabled:open,on_ready:move |ready|pack_ready.set(ready)}
                if status().state!="ready" {
                    div {class:"voiceover-intro",
                        span {class:"voiceover-icon",aria_hidden:"true",Captions {size:23,stroke_width:2}}
                        div {h3 {"English captions"} p {"Turn spoken audio into timed captions."}}
                    }
                    label {"Audio to caption",SettingsSelect {aria_label:"Audio track",disabled:busy(),selected:track,
                        options:session.read().as_ref().map(|s|s.project.tracks.iter().filter(|t|matches!(t.kind,TrackKind::Microphone|TrackKind::SystemAudio|TrackKind::GeneratedVoice|TrackKind::Audio|TrackKind::SoundEffects)).map(|t|(t.id.clone(),t.name.clone())).collect::<Vec<_>>()).unwrap_or_default()
                    }}
                    p {class:"voiceover-note","Your audio stays on this device. No upload needed."}
                }
                if busy(){div {role:"status",aria_live:"polite",class:"voiceover-progress",p {"Creating captions…"}progress {value:status().completed,max:status().total.max(1),aria_label:"Caption generation progress"}}}
                if status().state=="ready" {
                    div {class:"voiceover-intro",
                        span {class:"voiceover-icon",aria_hidden:"true",Captions {size:23,stroke_width:2}}
                        div {h3 {"Your captions are ready"} p {"{status().words} words · Review before applying"}}
                    }
                    div {class:"voiceover-caption-preview",role:"region",aria_label:"Generated caption preview",tabindex:"0",for segment in status().preview {
                        div {class:"voiceover-caption-row",key:"{segment.id}",
                            span {class:"voiceover-caption-time","{fmt_timeline_time(segment.start_ticks as f64/ticks,true)} – {fmt_timeline_time(segment.end_ticks as f64/ticks,true)}"}
                            p {"{segment.text()}"}
                        }
                    }}
                    p {class:"voiceover-note","Apply to edit the words and timing on the timeline. Existing captions will be replaced; your audio and video stay unchanged."}
                }
                if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
            }
            footer {
                button {class:"secondary compact",disabled:applying(),onclick:move |_|close.call(()),if busy(){"Cancel generation"}else{"Cancel"}}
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
                    button {class:"app-primary-action",disabled:busy()||track().is_empty()||!pack_ready(),onclick:move |_|{
                        let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};
                        owner.set(Some(revision.clone()));busy.set(true);error.set(String::new());status.set(Default::default());
                        let started_epoch=epoch();
                        spawn(async move{match caption_call::<String>("begin_editor_captions",serde_json::json!({"trackId":track(),"expectedRevision":revision})).await {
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
