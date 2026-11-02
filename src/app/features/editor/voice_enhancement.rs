use super::*;
use automatic_captions::caption_call;
#[derive(Deserialize, Clone, Default)]
struct VoiceStatus {
    state: String,
    progress: u64,
    error: Option<String>,
}
#[component]
pub(super) fn VoiceEnhancement(
    mut session: Signal<Option<EditorSessionInfo>>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) -> Element {
    let mut track = use_signal(String::new);
    let launch=try_consume_context::<ai_workflows::WorkflowDrafts>();
    use_effect(move ||{if let Some(mut launch)=launch {if let Some(id)=(launch.enhance_track)(){launch.enhance_track.set(None);track.set(id);}}});
    let mut backend = use_signal(|| "deepfilternet3".to_owned());
    let mut mode = use_signal(|| "standard".to_owned());
    use_effect(move ||{if let Some(mut draft)=launch {if let Some((preset,noise))=(draft.enhance_options)(){draft.enhance_options.set(None);if let Some(preset)=preset{mode.set(preset);}if let Some(noise)=noise{backend.set(noise);}}}});
    let mut request = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut loading_sample = use_signal(|| false);
    let mut status = use_signal(VoiceStatus::default);
    let mut error = use_signal(String::new);
    let mut sample = use_signal(|| None::<String>);
    let mut comparison = use_signal(|| "processed".to_owned());
    let mut epoch = use_signal(|| 0u64);
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let disposal = disposed.clone();
    let cancel = use_callback(move |()| {
        let id = request();
        epoch.set(epoch().wrapping_add(1));
        request.set(String::new());
        busy.set(false);
        status.set(Default::default());
        sample.set(None);
        if !id.is_empty() {
            spawn(async move {
                let args =
                    serde_wasm_bindgen::to_value(&serde_json::json!({"requestId":id})).unwrap();
                let _ = invoke("cancel_editor_voice", args).await;
            });
        }
    });
    use_drop(move || {
        disposal.set(true);
        let id = request.peek().clone();
        if !id.is_empty() {
            wasm_bindgen_futures::spawn_local(async move {
                let args =
                    serde_wasm_bindgen::to_value(&serde_json::json!({"requestId":id})).unwrap();
                let _ = invoke("cancel_editor_voice", args).await;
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
                    match caption_call::<VoiceStatus>(
                        "get_editor_voice_status",
                        serde_json::json!({"requestId":id}),
                    )
                    .await
                    {
                        Ok(next) if request.peek().as_str() == id && !disposed.get() => {
                            if next.state != "processing" {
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
    let voice_tracks = session
        .read()
        .as_ref()
        .map(|s| {
            s.project
                .tracks
                .iter()
                .filter(|t| {
                    matches!(
                        t.kind,
                        TrackKind::Microphone | TrackKind::Audio | TrackKind::GeneratedVoice
                    )
                })
                .map(|t| (t.id.clone(), t.name.clone()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let has_voice_tracks = !voice_tracks.is_empty();
    rsx! {section {class:"creator-voice-panel",
        div {class:"context-help-heading",h3 {"Enhance voice"}
        InfoHint {label:"Enhance voice",text:"Reduces background noise and makes speech clearer. Preview the result before applying. Your original stays unchanged."}}
        label {"Audio to enhance",SettingsSelect {disabled:busy()||applying()||!has_voice_tracks,aria_label:"Voice track",selected:track,on_change:move |_|cancel.call(()),
            options:voice_tracks,unavailable_label:if has_voice_tracks {"Choose spoken audio"}else{"No voice tracks available"}
        }}
        if !has_voice_tracks {p {class:"voice-enhancement-note","Record or import spoken audio to get started."}}
        label {"Enhancement",SettingsSelect {disabled:busy()||applying(),aria_label:"Voice enhancement",selected:mode,on_change:move |_|cancel.call(()),options:vec![("standard".into(),"Clean up noise".into()),("studio".into(),"Clean up + balance volume".into())]}
            span {class:"voice-enhancement-note",if mode()=="studio" {"Evens out quiet and loud speech."}else{"Keeps your natural volume."}}
        }
        details {class:"voice-enhancement-options",
            summary {"More options"}
            label {"Noise reduction model",SettingsSelect {disabled:busy()||applying(),aria_label:"Noise model",selected:backend,on_change:move |_|cancel.call(()),options:vec![("deepfilternet3".into(),"DeepFilterNet3 · Default".into()),("rnnoise".into(),"RNNoise · Alternative".into())]}}
        }
        if busy(){div {role:"status",aria_live:"polite",class:"creator-progress",progress {value:status().progress,max:1000,aria_label:"Voice enhancement progress"},span {"Enhancing your voice…"}}button {onclick:move |_|cancel.call(()),"Cancel"}}
        else if status().state=="ready" {
            div {class:"voice-enhancement-review",h4 {"Compare the result"}}
            div {class:"app-segmented-switch",role:"group",aria_label:"Audio comparison",for (value,label) in [("original","Original"),("processed","Enhanced")] {button {class:if comparison()==value{"active"}else{""},disabled:loading_sample()||applying(),aria_pressed:comparison()==value,onclick:move |_|{comparison.set(value.into());loading_sample.set(true);sample.set(None);let id=request();let version=epoch();spawn(async move {
                match caption_call::<String>("get_editor_voice_preview",serde_json::json!({"requestId":id,"processed":value=="processed"})).await{Ok(encoded) if epoch.try_read().ok().is_some_and(|v|*v==version)=>sample.set(Some(format!("data:audio/wav;base64,{encoded}"))),Err(e) if epoch.try_read().ok().is_some_and(|v|*v==version)=>error.set(e),_=>{}}if loading_sample.try_read().is_ok(){loading_sample.set(false);}
            });},"{label}"}}}
            if loading_sample(){p {role:"status","Loading comparison…"}}
            creator_audio_player::MicrophoneSamplePlayer {source:sample(),available:sample().is_some()}
            button {class:"app-primary-action",disabled:applying(),onclick:move |_|{applying.set(true);sample.set(None);error.set(String::new());spawn(async move {
                let result=caption_call::<EditorEditResult>("apply_editor_voice",serde_json::json!({"requestId":request()})).await;if applying.try_read().is_err(){return;}match result{Ok(result)=>{can_undo.set(result.can_undo);can_redo.set(result.can_redo);request.set(String::new());status.set(Default::default());
                    if let Ok(Some(active))=serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(invoke("get_editor_session",JsValue::UNDEFINED).await){session.set(Some(active));}
                },Err(e)=>error.set(e)}applying.set(false);
            });},if applying(){"Applying…"}else{"Apply enhanced voice"}}
            button {disabled:applying(),onclick:move |_|cancel.call(()),"Discard"}
        } else {button {class:"app-primary-action",disabled:track().is_empty(),onclick:move |_|{
            let Some(revision)=session.read().as_ref().and_then(|s|s.edit_revision.clone())else{return;};busy.set(true);error.set(String::new());let version=epoch();
            spawn(async move{match caption_call::<String>("begin_editor_voice",serde_json::json!({"trackId":track(),"backend":backend(),"mode":mode(),"expectedRevision":revision})).await{
                Ok(id) if epoch.try_read().ok().is_some_and(|v|*v==version)=>request.set(id),Ok(id)=>{let args=serde_wasm_bindgen::to_value(&serde_json::json!({"requestId":id})).unwrap();let _=invoke("cancel_editor_voice",args).await;},Err(e) if epoch.try_read().ok().is_some_and(|v|*v==version)=>{busy.set(false);error.set(e);},_=>{}
            }});
        },"Preview enhanced voice"}}
        p {class:"voice-enhancement-note","For speech, not music."}
        if !error().is_empty(){p {role:"alert",class:"editor-caption-form-error","{error}"}}
    }}
}
