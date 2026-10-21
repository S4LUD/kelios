use super::*;
use automatic_captions::caption_call;
#[path="voxcpm_controls.rs"]
mod voxcpm_controls;
#[path="offline_pack_controls.rs"]
pub(super) mod offline_pack_controls;

#[component]
pub(super) fn VoicePackInstallationNotice()->Element {
    rsx!{voxcpm_controls::InstallNotice {}}
}

#[derive(Clone,Copy)]
pub(super) struct NarrationLaunch {pub request:Signal<Option<Option<String>>>}

fn voiceover_caption_track(project:&ProjectManifest,selected:Option<&str>)->Option<String> {
    project.transcripts.iter().find(|track|!track.segments.is_empty()
        && selected.is_none_or(|id|track.segments.iter().any(|segment|format!("caption-segment:{}",segment.id)==id)))
        .map(|track|track.id.clone())
}

pub(super) fn request_voiceover(caption_segment:Option<String>) {
    if !pro_ui().access().ai_editing {request_pro("Voice creation requires Pro.");return;}
    if let Some(mut launch)=try_consume_context::<NarrationLaunch>() {launch.request.set(Some(caption_segment));}
}

#[component]
pub(super) fn NarrationTrigger() -> Element {
    rsx! {button {class:"editor-caption-generate",onclick:move |_|request_voiceover(None),
        Volume2 {size:16},span {"Create voiceover"},span {class:"editor-pro-badge","Pro"}}}
}

#[derive(Clone,Copy)]
pub(super) struct NarrationFeedback {
    pub notice:Signal<String>,
    pub reveal:Signal<Option<(String,Vec<String>)>>,
}

pub(super) fn can_export_voice(project:&ProjectManifest,id:&str)->bool {
    project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id)
        .is_some_and(|clip|project.assets.iter().any(|asset|asset.id==clip.asset_id && asset.generated && asset.kind==kelios_project::AssetKind::Audio))
}

#[derive(Deserialize)]
struct VoiceExportResult {canceled:bool,destination:Option<String>}
pub(super) fn export_voice_clip(id:String,session:Signal<Option<EditorSessionInfo>>,mut error:Signal<String>) {
    if editor_commands::editor_edits_pending(){error.set("Wait for the current edit to save before exporting.".into());return;}
    if !pro_ui().access().ai_editing {request_pro("Voiceover export requires Pro.");return;}
    let Some(owner)=session.peek().as_ref().cloned() else{return;};
    if !can_export_voice(&owner.project,&id){return;}
    let Some(revision)=owner.edit_revision.clone() else{return;};
    let Some(mut feedback)=try_consume_context::<NarrationFeedback>() else{return;};
    feedback.notice.set("Preparing voiceover export…".into());
    spawn(async move {
        let result=caption_call::<VoiceExportResult>("export_editor_voice_clip",serde_json::json!({"clipId":id,"expectedRevision":revision})).await;
        if !session.peek().as_ref().is_some_and(|current|current.output_path==owner.output_path && current.native_session_id()==owner.native_session_id()){return;}
        if feedback.notice.peek().as_str()=="Preparing voiceover export…"{feedback.notice.set(String::new());}
        match result {
            Ok(result) if !result.canceled=>feedback.notice.set(format!("Voiceover exported: {}",result.destination.unwrap_or_default())),
            Ok(_)=>{},Err(message)=>error.set(message),
        }
    });
}

fn added_voice_clips(before:&ProjectManifest,after:&ProjectManifest)->Vec<String> {
    after.tracks.iter().filter(|track|track.kind==TrackKind::Audio)
        .flat_map(|track|&track.clips).filter(|clip| {
            after.assets.iter().any(|asset|asset.id==clip.asset_id && asset.generated
                && !before.assets.iter().any(|old|old.id==asset.id))
        }).map(|clip|clip.id.clone()).collect()
}

static VOICE_PREVIEWS: [(&str,Asset);11] = [
    ("af",asset!("/assets/voice-previews/af.wav")),
    ("af_bella",asset!("/assets/voice-previews/af_bella.wav")),
    ("af_nicole",asset!("/assets/voice-previews/af_nicole.wav")),
    ("af_sarah",asset!("/assets/voice-previews/af_sarah.wav")),
    ("af_sky",asset!("/assets/voice-previews/af_sky.wav")),
    ("am_adam",asset!("/assets/voice-previews/am_adam.wav")),
    ("am_michael",asset!("/assets/voice-previews/am_michael.wav")),
    ("bf_emma",asset!("/assets/voice-previews/bf_emma.wav")),
    ("bf_isabella",asset!("/assets/voice-previews/bf_isabella.wav")),
    ("bm_george",asset!("/assets/voice-previews/bm_george.wav")),
    ("bm_lewis",asset!("/assets/voice-previews/bm_lewis.wav")),
];

fn voice_preview_source(id:&str)->Option<String> {
    VOICE_PREVIEWS.iter().find(|(voice,_)|*voice==id).map(|(_,asset)|asset.to_string())
}

fn voiceover_elapsed(seconds:u64)->String {
    format!("{}:{:02}",seconds/60,seconds%60)
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    #[test]
    fn voice_export_only_targets_generated_audio_clips() {
        let mut project=ProjectManifest::new("export",5.0,30);
        for (id,generated) in [("voice",true),("music",false)] {
            project.assets.push(kelios_project::ProjectAsset{id:id.into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated,relative_path:format!("{id}.wav"),duration_ticks:1_000_000,waveform:None});
            project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:id.into(),timeline_start_ticks:0,as_element:false}).unwrap();
        }
        for clip in project.tracks.iter().flat_map(|track|&track.clips) {assert_eq!(can_export_voice(&project,&clip.id),clip.asset_id=="voice");}
        assert!(!can_export_voice(&project,"deleted"));
    }
    #[test]
    fn generation_elapsed_does_not_wrap_at_an_hour() {
        for (seconds,label) in [(0,"0:00"),(9,"0:09"),(61,"1:01"),(3601,"60:01")] {
            assert_eq!(voiceover_elapsed(seconds),label);
        }
    }
    #[test]
    fn every_selectable_voice_has_a_bundled_preview() {
        for voice in kelios_project::NARRATION_VOICES {assert!(voice_preview_source(voice.id).is_some());}
        assert_eq!(VOICE_PREVIEWS.len(),kelios_project::NARRATION_VOICES.len());
        assert!(voice_preview_source("../../anything").is_none());
    }
    #[test]
    fn context_menu_uses_the_clicked_caption_track_and_rejects_deleted_captions() {
        let mut project=ProjectManifest::new("captions",5.0,30);
        for id in ["first","second"] {
            project.transcripts.push(kelios_project::TranscriptTrack {id:id.into(),language:"en".into(),source_track_id:None,
                segments:vec![kelios_project::TranscriptSegment {id:format!("segment-{id}"),start_ticks:0,end_ticks:1_000_000,linked_media:false,words:Vec::new()}]});
        }
        assert_eq!(voiceover_caption_track(&project,None),Some("first".into()));
        assert_eq!(voiceover_caption_track(&project,Some("caption-segment:segment-second")),Some("second".into()));
        assert_eq!(voiceover_caption_track(&project,Some("caption-segment:deleted")),None);
        project.transcripts.clear();
        assert_eq!(voiceover_caption_track(&project,None),None);
    }
    #[test]
    fn completion_selects_only_new_generated_audio_not_existing_media() {
        let mut before=ProjectManifest::new("demo",5.0,30);
        for (id,generated) in [("old-voice",true),("music",false)] {
            before.assets.push(kelios_project::ProjectAsset {id:id.into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated,relative_path:format!("{id}.wav"),duration_ticks:1000,waveform:None});
            before.apply_edit(EditOperation::AddAssetToTimeline {asset_id:id.into(),timeline_start_ticks:0,as_element:false}).unwrap();
        }
        let mut after=before.clone();
        for (id,generated) in [("new-voice-1",true),("new-voice-2",true),("new-import",false)] {
            after.assets.push(kelios_project::ProjectAsset {id:id.into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated,relative_path:format!("{id}.wav"),duration_ticks:1000,waveform:None});
            after.apply_edit(EditOperation::AddAssetToTimeline {asset_id:id.into(),timeline_start_ticks:0,as_element:false}).unwrap();
        }
        let ids=added_voice_clips(&before,&after);
        assert_eq!(ids.len(),2);
        for id in ids {
            assert!(after.tracks.iter().flat_map(|track|&track.clips).any(|clip|clip.id==id && clip.asset_id.starts_with("new-voice-")));
        }
        assert!(added_voice_clips(&after,&after).is_empty());
    }
}

#[derive(Deserialize)]
struct NarrationStatus {
    #[serde(default)]
    section_completed:u64,
    #[serde(default)]
    section_total:u64,
    #[serde(default)]
    phase:String,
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
    playing: Signal<bool>,
) -> Element {
    let mut feedback=use_context::<NarrationFeedback>();
    let mut open = use_signal(|| false);
    let mut text = use_signal(String::new);
    let mut caption_track = use_signal(|| None::<String>);
    let mut caption_segment = use_signal(|| None::<String>);
    let engine=use_signal(||"kokoro".to_owned());
    let vox=voxcpm_controls::use_vox_state(open,engine);
    let mut kokoro_ready=use_signal(||false);
    let voice_id=use_signal(||kelios_project::NarrationOptions::default().voice_id);
    let mut preview_switching=use_signal(||false);
    let mut preview_epoch=use_signal(||0u64);
    use_effect(move || {
        let _=voice_id();
        let show=open();
        let next=preview_epoch.peek().wrapping_add(1);
        preview_epoch.set(next);
        preview_switching.set(show);
        if show {
            spawn(async move {
                sleep_ms(1000).await;
                if preview_epoch.try_read().ok().is_some_and(|epoch|*epoch==next) {
                    if let Ok(mut switching)=preview_switching.try_write() {*switching=false;}
                }
            });
        }
    });
    let mut completed = use_signal(|| 0u64);
    let mut total = use_signal(|| 0u64);
    let mut section_completed=use_signal(||0u64);
    let mut section_total=use_signal(||0u64);
    let mut generation_phase=use_signal(String::new);
    let mut request = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut generation_started = use_signal(|| 0.0f64);
    let mut generation_elapsed = use_signal(|| 0u64);
    // A UI-only clock: never restarts or changes the inference/status-polling job.
    // Peek avoids subscribing this long-lived future to its own signal writes.
    use_future(move || async move {
        loop {
            sleep_ms(1000).await;
            if *busy.peek() || *applying.peek() {
                let seconds=((js_sys::Date::now()-*generation_started.peek()).max(0.0)/1000.0) as u64;
                if *generation_elapsed.peek()!=seconds {generation_elapsed.set(seconds);}
            }
        }
    });
    let mut error = use_signal(String::new);
    let mut epoch = use_signal(|| 0u64);
    let mut owner = use_signal(|| None::<EditorRevisionInfo>);
    let mut launch=use_context::<NarrationLaunch>();
    use_effect(move || {
        let Some(segment)=(launch.request)() else {return;};
        launch.request.set(None);
        if *busy.peek() || *applying.peek() {return;}
        if !pro_ui().access().ai_editing {request_pro("Voice creation requires Pro.");return;}
        let track=session.peek().as_ref().and_then(|active|voiceover_caption_track(&active.project,segment.as_deref()));
        if segment.is_some() && track.is_none() {return;}
        caption_track.set(track);
        caption_segment.set(segment.and_then(|id|id.strip_prefix("caption-segment:").map(str::to_owned)));
        error.set(String::new());
        open.set(true);
    });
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
                        // A temporarily unreadable native progress file is not
                        // a phase reset. Keep the last known section snapshot.
                        if next.section_total>0 || *section_total.peek()==0 {
                            if *section_completed.peek()!=next.section_completed {section_completed.set(next.section_completed);}
                            if *section_total.peek()!=next.section_total {section_total.set(next.section_total);}
                            if *generation_phase.peek()!=next.phase {generation_phase.set(next.phase.clone());}
                        }
                    }
                    match next {
                        Ok(next) if next.state == "ready" => {
                            busy.set(false);
                            applying.set(true);
                            let before=session.peek().clone();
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
                                    let mut refreshed=false;
                                    if let Ok(Some(active)) =
                                        serde_wasm_bindgen::from_value::<Option<EditorSessionInfo>>(
                                            invoke("get_editor_session", JsValue::UNDEFINED).await,
                                        )
                                    {
                                        if disposed.get() {break;}
                                        if let Some(before)=before.as_ref().filter(|before|before.output_path==active.output_path && before.native_session_id()==active.native_session_id()) {
                                            if session.peek().as_ref().is_some_and(|current|current.output_path==before.output_path && current.native_session_id()==before.native_session_id()) {
                                                let ids=added_voice_clips(&before.project,&result.project);
                                                let count=ids.len();
                                                can_undo.set(result.can_undo);
                                                can_redo.set(result.can_redo);
                                                session.set(Some(active));
                                                feedback.reveal.set(Some((before.output_path.clone(),ids)));
                                                feedback.notice.set(if count==1 {"Your audio clip is ready on the timeline.".into()}else{format!("{count} audio clips are ready on the timeline.")});
                                                refreshed=true;
                                            }
                                        }
                                    }
                                    if disposed.get() {break;}
                                    if !refreshed && before.as_ref().is_some_and(|before|session.peek().as_ref().is_some_and(|current|current.output_path==before.output_path && current.native_session_id()==before.native_session_id())) {
                                        feedback.notice.set("Saved successfully. Reopen the project to see your audio clips.".into());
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
        .cloned()
        .map(|mut track| {
            if let Some(id)=caption_segment() {track.segments.retain(|segment|segment.id==id);}
            track
        });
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
    let ready = (if engine()=="voxcpm2"{vox.ready()}else{kokoro_ready()}) && if caption_track().is_some() {
        transcript
            .as_ref()
            .is_some_and(|track| !track.segments.is_empty())
    } else {
        !text().trim().is_empty()
    };
    let selected_voice_name=kelios_project::NARRATION_VOICES.iter()
        .find(|voice|voice.id==voice_id()).map_or("Selected voice",|voice|voice.name);
    rsx! {
        AppDialog {id:"create-voice-dialog",title:"Create voiceover",close_disabled:applying(),
            on_close:move |_|{cancel.call(());open.set(false);},
            div {class:"app-dialog-body editor-tools-body voiceover-body",
                div {class:"voiceover-intro",
                    span {class:"voiceover-icon",aria_hidden:"true",AudioLines {size:23,stroke_width:2}}
                    div {h3 {if engine()=="voxcpm2"{"Multilingual narrator"}else{"English narrator"}} p {"Create a voiceover on your device."}}
                }
                section {class:"voiceover-configuration",aria_label:"Voice configuration",
                label {class:"voiceover-script-label","Voice engine",
                    SettingsSelect {aria_label:"Voice engine",selected:engine,disabled:busy()||applying(),
                        options:vec![("kokoro".into(),"Kokoro · English · lightweight".into()),("voxcpm2".into(),"VoxCPM2 · Multilingual".into())],
                        on_change:move |_|{error.set(String::new());}}
                }
                if engine()=="voxcpm2" {
                    voxcpm_controls::VoxControls {state:vox,disabled:busy()||applying(),error}
                } else {
                offline_pack_controls::OfflinePackControl {pack_id:"kokoro",enabled:open,on_ready:move |ready|kokoro_ready.set(ready)}
                div {class:"voiceover-voice-controls",
                    label {"Voice",SettingsSelect {aria_label:"Narrator voice",selected:voice_id,disabled:busy()||applying(),
                        options:kelios_project::NARRATION_VOICES.iter().map(|voice|(voice.id.to_owned(),voice.name.to_owned())).collect::<Vec<_>>(),
                        on_change:move |_|{error.set(String::new());}}}
                }
                div {class:"voiceover-sample",
                    div {class:"voiceover-preview-heading",span {"Voice preview"}span {"Normal speed · Offline"}}
                    div {class:"voiceover-preview-status",role:"status",aria_live:"polite",aria_atomic:"true",
                        if preview_switching() {span {class:"voiceover-preview-spinner",aria_hidden:"true"}}
                        span {if preview_switching() {"Switching to {selected_voice_name}…"}else{"Ready · {selected_voice_name}"}}
                    }
                    creator_audio_player::MicrophoneSamplePlayer {
                        source:if open(){voice_preview_source(&voice_id())}else{None},available:open()&&!busy()&&!applying(),
                        on_play:move |_|{if playing() {toggle_editor_preview(playing,playhead_seconds);}}}
                    p {class:"voiceover-note","A short sample. Nothing is added to your project."}
                }
                }
                }
                section {class:"voiceover-content",aria_label:"Voiceover content",
                if caption_track().is_some() && caption_segment().is_some() {
                    p {class:"voiceover-note","Selected caption only. Adds a new audio clip; existing audio is kept."}
                }
                div {class:"segmented app-choice-switch voiceover-source-switch",role:"group",aria_label:"Voiceover source",
                button {class:if caption_track().is_some(){"seg active"}else{"seg"},aria_pressed:caption_track().is_some(),disabled:busy()||applying()||!has_captions,
                    onclick:move |_|{
                        if let Some(active)=session.read().as_ref() {
                            if let Some(transcript)=active.project.transcripts.iter().find(|t|!t.segments.is_empty()
                                && caption_segment().as_ref().is_none_or(|id|t.segments.iter().any(|s|&s.id==id))) {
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
                        div {class:"voiceover-preview-heading",span {"Caption preview"} span {"{transcript.segments.len()} clips · Matches caption length"}}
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
                    p {class:"voiceover-note","Starts at normal speed. If needed, speech speeds up only enough to fit—up to 20%. Voice clips match your captions’ start and end. Longer lines need more caption time or shorter text."}
                } else {
                    label {class:"voiceover-script-label voiceover-writing-area","Your script",
                        textarea {class:"app-text-field",aria_label:"Voiceover text",rows:"5",maxlength:"4000",value:"{text}",disabled:busy()||applying(),placeholder:"What would you like the narrator to say?",oninput:move |event|text.set(event.value())}}
                    div {class:"voiceover-script-meta",span {"Starts at {fmt_timeline_time(playhead_seconds(),true)}"} span {"{text().chars().count()} / 4,000"}}
                }
                if !error().is_empty() {p {role:"alert",class:"editor-caption-form-error","{error}"}}
                }
            }
            footer {class:"voiceover-footer",
                if busy() || applying() {
                    div {class:"voiceover-progress voiceover-generation-progress",
                        div {class:"voiceover-generation-heading",
                            span {class:"voiceover-preview-spinner",aria_hidden:"true"}
                            p {role:"status",aria_live:"polite",
                                if applying() {"Adding voiceover…"}
                                else if generation_phase()=="verifying" {"Checking voice resources…"}
                                else if generation_phase()=="assembling" || generation_phase()=="complete" {"Assembling and validating voiceover…"}
                                else if section_total()>0 && section_completed()==0 {"Loading model and generating speech…"}
                                else if total()>0 {"Creating your voiceover…"}
                                else {"Preparing your voiceover…"}
                            }
                            span {class:"voiceover-generation-elapsed",role:"timer",aria_live:"off","{voiceover_elapsed(generation_elapsed())} elapsed"}
                        }
                        p {class:"voiceover-generation-counter",
                            if applying() {"Saving the finished audio to your timeline"}
                            else if section_total()>0 {"{section_completed().min(section_total())} of {section_total} sections completed"}
                            else if total()>1 {"{completed().min(total())} of {total} clips completed"}
                            else {"Processing on your device"}
                        }
                        div {class:"voiceover-generation-bar",role:"progressbar",
                            "data-indeterminate":(section_completed()==0 && !(total()>1 && completed()>0)).to_string(),
                            aria_valuemin:"0",aria_valuemax:if section_total()>0 {section_total().to_string()}else{total().max(1).to_string()},
                            aria_valuenow:if section_completed()>0 {Some(section_completed().min(section_total()).to_string())}
                                else if total()>1 && completed()>0 {Some(completed().min(total()).to_string())}else{None},
                            aria_label:if section_total()>0 {"Completed voiceover sections"}else{"Voiceover creation progress"},
                            span {class:"voiceover-generation-fill",style:format!("width:{:.3}%;",if section_total()>0 {section_completed().min(section_total()) as f64*100.0/section_total() as f64}
                                else if total()>1 {completed().min(total()) as f64*100.0/total() as f64}else{0.0})}
                        }
                            p {class:"voiceover-generation-hint",
                                if applying() {"Finishing the saved audio. Your existing media is kept."}
                                else if engine()=="voxcpm2" {"VoxCPM2 can take several minutes, especially for voice cloning on CPU. You can cancel generation below."}
                                else {"Generating speech on your device. You can cancel generation below."}
                            }
                    }
                }
                button {class:"secondary compact",disabled:applying(),onclick:move |_|{cancel.call(());open.set(false);},if busy(){"Cancel generation"}else if vox.installing(){"Continue editing"}else{"Close"}}
                button {class:"app-primary-action",disabled:busy()||applying()||!ready,onclick:move |_|{
                    let Some(active)=session.read().as_ref().cloned() else {return;};
                    let Some(revision)=active.edit_revision else {return;};
                    let start=if caption_track().is_some(){0}else{(playhead_seconds().max(0.0)*f64::from(active.project.timebase.ticks_per_second)).round() as u64};
                    owner.set(Some(revision.clone()));busy.set(true);error.set(String::new());
                    generation_started.set(js_sys::Date::now());generation_elapsed.set(0);
                    completed.set(0);total.set(0);
                    section_completed.set(0);section_total.set(0);generation_phase.set(String::new());
                    let started=epoch();
                    let caption_id=caption_track();
                    let segment_id=if caption_id.is_some(){caption_segment()}else{None};
                    let voice_text=if caption_id.is_some(){String::new()}else{text()};
                    let options=kelios_project::NarrationOptions{voice_id:voice_id(),speed_percent:100};
                    let advanced=if engine()=="voxcpm2"{Some(vox.options())}else{None};
                    spawn(async move{
                        let result=caption_call::<String>("begin_editor_narration",serde_json::json!({"text":voice_text,"startTicks":start,"captionTrackId":caption_id,"captionSegmentId":segment_id,"expectedRevision":revision,"voice":options,"preview":false,"voxcpm2":advanced})).await;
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
