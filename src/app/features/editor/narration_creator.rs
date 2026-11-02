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

    if let Some(mut launch)=try_consume_context::<NarrationLaunch>() {launch.request.set(Some(caption_segment));}
}

#[component]
pub(super) fn NarrationTrigger() -> Element {
    rsx! {button {class:"editor-caption-generate",onclick:move |_|request_voiceover(None),
        Volume2 {size:16},span {"Create voiceover"},}}
}

#[derive(Clone,Copy)]
pub(super) struct NarrationFeedback {
    pub notice:Signal<String>,
    pub reveal:Signal<Option<(String,Vec<String>)>>,
}

pub(super) fn can_export_voice(project:&ProjectManifest,id:&str)->bool {
    project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id)
        .is_some_and(|clip|project.assets.iter().any(|asset|asset.id==clip.asset_id && asset.kind==kelios_project::AssetKind::Audio))
}

#[derive(Deserialize)]
struct VoiceExportResult {canceled:bool,destination:Option<String>}
pub(super) fn export_voice_clip(id:String,session:Signal<Option<EditorSessionInfo>>,mut error:Signal<String>) {
    if editor_commands::editor_edits_pending(){error.set("Wait for the current edit to save before exporting.".into());return;}

    let Some(owner)=session.peek().as_ref().cloned() else{return;};
    if !can_export_voice(&owner.project,&id){return;}
    let Some(revision)=owner.edit_revision.clone() else{return;};
    let Some(mut feedback)=try_consume_context::<NarrationFeedback>() else{return;};
    feedback.notice.set("Preparing audio export…".into());
    spawn(async move {
        let result=caption_call::<VoiceExportResult>("export_editor_voice_clip",serde_json::json!({"clipId":id,"expectedRevision":revision})).await;
        if !session.peek().as_ref().is_some_and(|current|current.output_path==owner.output_path && current.native_session_id()==owner.native_session_id()){return;}
        if feedback.notice.peek().as_str()=="Preparing audio export…"{feedback.notice.set(String::new());}
        match result {
            Ok(result) if !result.canceled=>feedback.notice.set(format!("Audio exported: {}",result.destination.unwrap_or_default())),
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
    fn audio_export_targets_imported_and_generated_audio_clips() {
        let mut project=ProjectManifest::new("export",5.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        for (id,generated) in [("voice",true),("music",false)] {
            project.assets.push(kelios_project::ProjectAsset{id:id.into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated,relative_path:format!("{id}.wav"),duration_ticks:1_000_000,waveform:None});
            project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:id.into(),timeline_start_ticks:0,as_element:false}).unwrap();
        }
        for clip in project.tracks.iter().flat_map(|track|&track.clips) {
            assert_eq!(can_export_voice(&project,&clip.id),matches!(clip.asset_id.as_str(),"voice"|"music"));
        }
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
    #[serde(default)] device:String,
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
#[derive(Deserialize)]
struct NarrationActivity {id:String,output_path:String,elapsed_seconds:u64,status:NarrationStatus,#[serde(default)]recipe:Option<NarrationRecipe>}
#[derive(Deserialize)]
struct NarrationRecipe {
    text:String,start_ticks:u64,caption_track:Option<String>,caption_segment:Option<String>,
    story:bool,voice:kelios_project::NarrationOptions,voxcpm2:Option<kelios_project::VoxCpmOptions>,reference_name:Option<String>,
    #[serde(default)]create_captions:bool,
}

/// A native job remains visible after its editor has unmounted. Returning to
/// its project reconnects the editor controller; another project never owns it.
#[component]
pub(super) fn NarrationAwayNotice(workspace:Signal<String>,mut error:Signal<String>,transition:Signal<WorkspaceTransition>,
    initial_session:Signal<Option<EditorSessionInfo>>,disabled:bool)->Element {
    let mut activity=use_signal(||None::<NarrationActivity>);
    use_future(move||async move{loop{
        if let Ok(jobs)=caption_call::<Vec<NarrationActivity>>("get_editor_narration_activity",serde_json::json!({})).await {
            if activity.try_read().is_err(){break;}activity.set(jobs.into_iter().next());
        }
        sleep_ms(1000).await;
    }});
    let here=workspace.read().starts_with("editor").then(||initial_session.read().as_ref().map(|s|s.output_path.clone())).flatten();
    rsx! {if let Some(job)=activity.read().as_ref().filter(|job|Some(&job.output_path)!=here.as_ref()) {
        aside {class:"voiceover-background-notice",aria_label:"Background voice generation",
            strong {if job.status.state=="running"{"Creating voiceover…"}else if job.status.state=="ready"{"Voiceover ready"}else{"Voice creation stopped"}}
            if !job.status.device.is_empty(){p {"{job.status.device}"}}
            p {aria_live:"off","{voiceover_elapsed(job.elapsed_seconds)} elapsed"}
            div {class:"voiceover-background-actions",
                button {r#type:"button",class:"secondary compact",disabled,onclick:{let path=job.output_path.clone();move |_|workspace_switcher::open_project_in_editor(path.clone(),workspace,error,transition,initial_session)},"Open project"}
                button {r#type:"button",class:"secondary compact",onclick:{let id=job.id.clone();move |_|{let id=id.clone();spawn(async move{if let Err(e)=caption_call::<serde_json::Value>("cancel_editor_narration",serde_json::json!({"requestId":id})).await{error.set(e);}});}},if job.status.state=="running"{"Cancel"}else{"Discard"}}
            }
        }
    }}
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
    let mut engine=use_signal(||"kokoro".to_owned());
    let mut story=use_signal(||true);
    let mut create_captions=use_signal(||true);
    let mut story_ready=use_signal(||false);
    let mut retain_reference=use_signal(||false);
    let vox=voxcpm_controls::use_vox_state(open,engine,retain_reference);
    let mut kokoro_ready=use_signal(||false);
    let mut voice_id=use_signal(||kelios_project::NarrationOptions::default().voice_id);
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
    let mut generation_device=use_signal(String::new);
    let mut ready_to_add=use_signal(||false);
    let mut request = use_signal(String::new);
    let mut busy = use_signal(|| false);
    let mut applying = use_signal(|| false);
    let mut generation_started = use_signal(|| 0.0f64);
    let mut generation_elapsed = use_signal(|| 0u64);
    let mut generation_position=use_signal(||0.0f64);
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
    let mut launch=use_context::<NarrationLaunch>();
    let mut assistant_draft=try_consume_context::<ai_workflows::WorkflowDrafts>();
    use_effect(move || {
        let Some(segment)=(launch.request)() else {return;};
        launch.request.set(None);
        if *busy.peek() || *applying.peek() || !request.peek().is_empty() {
            if let Some(drafts)=assistant_draft.as_mut(){drafts.voice.set(None);}
            open.set(true);return;
        }

        let track=session.peek().as_ref().and_then(|active|voiceover_caption_track(&active.project,segment.as_deref()));
        if segment.is_some() && track.is_none() {return;}
        caption_track.set(track);
        caption_segment.set(segment.and_then(|id|id.strip_prefix("caption-segment:").map(str::to_owned)));
        if let Some(drafts)=assistant_draft.as_mut() {
            if let Some(draft)=(drafts.voice)() {
                drafts.voice.set(None);
                let advanced=draft.voice_mode.as_deref().is_some_and(|m|m!="narration")||draft.guidance.as_ref().is_some_and(|g|!g.is_empty());
                engine.set(draft.engine.unwrap_or_else(||if advanced{"voxcpm2".into()}else{"kokoro".into()}));
                if let Some(script)=draft.script {text.set(script);caption_track.set(None);caption_segment.set(None);}
                if let Some(id)=draft.voice_id {voice_id.set(id);}
                if let Some(value)=draft.story {story.set(value);}
                if let Some(value)=draft.create_captions {create_captions.set(value);}
                let mode=draft.voice_mode.as_deref().or_else(||draft.guidance.as_ref().filter(|g|!g.is_empty()).map(|_|"voice_design"));
                vox.apply_assistant_draft(mode,draft.guidance.as_deref());
            }
        }
        error.set(String::new());
        open.set(true);
    });
    let disposed = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(false)));
    let disposal = disposed.clone();
    let cancel = use_callback(move |()| {
        let id = request();
        request.set(String::new());
        busy.set(false);
        ready_to_add.set(false);
        retain_reference.set(false);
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
    // Native jobs survive editor navigation. Reconnect only to this project's
    // retained job; ordinary project edits never cancel synthesis.
    use_effect(move || {
        let path=session.peek().as_ref().map(|s|s.output_path.clone());
        spawn(async move {
            if let Ok(jobs)=caption_call::<Vec<NarrationActivity>>("get_editor_narration_activity",serde_json::json!({})).await {
                if let Some(job)=jobs.into_iter().find(|job|Some(&job.output_path)==path.as_ref()) {
                    if request.try_read().ok().is_none_or(|id|!id.is_empty()) {return;}
                    request.set(job.id);generation_elapsed.set(job.elapsed_seconds);
                    if let Some(recipe)=job.recipe {
                        retain_reference.set(true);
                        let ticks=session.peek().as_ref().map_or(1,|s|s.project.timebase.ticks_per_second.max(1));
                        generation_position.set(recipe.start_ticks as f64/f64::from(ticks));
                        text.set(recipe.text);caption_track.set(recipe.caption_track);caption_segment.set(recipe.caption_segment);
                        story.set(recipe.story);create_captions.set(recipe.create_captions);voice_id.set(recipe.voice.voice_id);
                        if let Some(options)=recipe.voxcpm2 {engine.set("voxcpm2".into());vox.restore(options,recipe.reference_name);}
                        else {engine.set("kokoro".into());}
                    }
                    generation_started.set(js_sys::Date::now()-job.elapsed_seconds as f64*1000.0);
                    generation_device.set(job.status.device);
                    if job.status.state=="failed" {error.set(job.status.error.unwrap_or_else(||"Voice creation failed.".into()));}
                    else {busy.set(true);}
                }
            }
        });
    });
    use_drop(move || {
        disposal.set(true);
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
                        if *generation_device.peek()!=next.device {generation_device.set(next.device.clone());}
                        completed.set(next.completed);
                        total.set(next.total);
                        // A temporarily unreadable native progress file is not
                        // a phase reset. Keep the last known section snapshot.
                        if next.phase=="retrying_cpu" || next.section_total>0 || *section_total.peek()==0 {
                            if *section_completed.peek()!=next.section_completed {section_completed.set(next.section_completed);}
                            if *section_total.peek()!=next.section_total {section_total.set(next.section_total);}
                            if *generation_phase.peek()!=next.phase {generation_phase.set(next.phase.clone());}
                        }
                    }
                    match next {
                        Ok(next) if next.state == "ready" => {
                            busy.set(false);
                            applying.set(true);
                            ready_to_add.set(true);
                            let _transaction=wait_for_editor_edits().await;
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
                                    ready_to_add.set(false);
                                    retain_reference.set(false);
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
    let story_enabled=engine()=="voxcpm2" && caption_track().is_none() && story();
    let ready = (engine()!="voxcpm2" || story_ready() || !vox.needs_story_runtime()) && (if engine()=="voxcpm2"{vox.ready()}else{kokoro_ready()}) && if caption_track().is_some() {
        transcript
            .as_ref()
            .is_some_and(|track| !track.segments.is_empty())
    } else {
        !text().trim().is_empty()
    };
    let selected_voice_name=kelios_project::NARRATION_VOICES.iter()
        .find(|voice|voice.id==voice_id()).map_or("Selected voice",|voice|voice.name);
    let narration_position=if busy()||!request().is_empty(){generation_position()}else{playhead_seconds()};
    let start_generation=use_callback(move |()| {
                    if *busy.peek() || *applying.peek() || *ready_to_add.peek() {return;}
                    let Some(active)=session.read().as_ref().cloned() else {return;};
                    let Some(revision)=active.edit_revision else {return;};
                    let start=if caption_track().is_some(){0}else{(playhead_seconds().max(0.0)*f64::from(active.project.timebase.ticks_per_second)).round() as u64};
                    generation_position.set(start as f64/f64::from(active.project.timebase.ticks_per_second.max(1)));
                    request.set(String::new());busy.set(true);retain_reference.set(true);error.set(String::new());
                    generation_started.set(js_sys::Date::now());generation_elapsed.set(0);
                    completed.set(0);total.set(0);
                    section_completed.set(0);section_total.set(0);generation_phase.set(String::new());generation_device.set(String::new());ready_to_add.set(false);
                    let started=epoch();
                    let caption_id=caption_track();
                    let segment_id=if caption_id.is_some(){caption_segment()}else{None};
                    let voice_text=if caption_id.is_some(){String::new()}else{text()};
                    let options=kelios_project::NarrationOptions{voice_id:voice_id(),speed_percent:100};
                    let advanced=if engine()=="voxcpm2"{Some(vox.options())}else{None};
                    let story_request=story_enabled;
                    let captions_request=story_request && create_captions();
                    spawn(async move{
                        let result=caption_call::<String>("begin_editor_narration",serde_json::json!({"text":voice_text,"startTicks":start,"captionTrackId":caption_id,"captionSegmentId":segment_id,"expectedRevision":revision,"voice":options,"preview":false,"voxcpm2":advanced,"story":story_request,"createCaptions":captions_request})).await;
                        match result {
                            Ok(id) if epoch.try_read().ok().is_some_and(|e|*e==started)=>{request.set(id);},
                            Ok(id)=>{let _=caption_call::<serde_json::Value>("cancel_editor_narration",serde_json::json!({"requestId":id})).await;},
                            Err(message) if epoch.try_read().ok().is_some_and(|e|*e==started)=>{busy.set(false);retain_reference.set(false);error.set(message);},
                            _=>{}
                        }
                    });

    });
    rsx! {
        if !open() && (busy() || applying() || !request().is_empty()) {
            aside {class:"voiceover-background-notice",aria_label:"Background voice generation",
                div {class:"context-help-heading",
                    if busy() || applying() {span {class:"voiceover-preview-spinner",aria_hidden:"true"}}
                    strong {if applying(){"Adding voiceover…"}else if busy(){"Creating voiceover…"}else if ready_to_add(){"Voiceover ready"}else{"Voice creation stopped"}}
                    span {aria_live:"off","{voiceover_elapsed(generation_elapsed())}"}
                }
                if !generation_device().is_empty(){p {"{generation_device}"}}
                if busy() && section_total()>0 {p {"{section_completed} / {section_total} sentences"}}
                if !error().is_empty(){p {class:"editor-caption-form-error",role:"alert","{error}"}}
                div {class:"voiceover-background-actions",
                    button {r#type:"button",class:"secondary compact",onclick:move |_|open.set(true),"Details"}
                    if !busy() && !applying() && !ready_to_add() && engine()=="voxcpm2" && vox.uses_gpu() {
                        button {r#type:"button",class:"secondary compact",onclick:move |_|{vox.use_cpu();start_generation.call(());},"Retry on CPU"}
                    }
                    if ready_to_add() && !busy() && !applying(){button {r#type:"button",class:"app-primary-action",onclick:move |_|{error.set(String::new());busy.set(true);},"Add voiceover"}}
                    button {r#type:"button",class:"secondary compact",disabled:applying(),onclick:move |_|cancel.call(()),if busy(){"Cancel"}else{"Dismiss"}}
                }
            }
        }
        AppDialog {id:"create-voice-dialog",title:"Create voiceover",close_disabled:applying()||(busy()&&request().is_empty()),
            on_close:move |_|open.set(false),
            div {class:"app-dialog-body editor-tools-body voiceover-body",
                div {class:"voiceover-intro",
                    span {class:"voiceover-icon",aria_hidden:"true",AudioLines {size:23,stroke_width:2}}
                    div {h3 {if engine()=="voxcpm2"{"Multilingual narrator"}else{"English narrator"}}}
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
                }
                }
                }
                section {class:"voiceover-content",aria_label:"Voiceover content",
                if caption_track().is_some() && caption_segment().is_some() {
                    p {class:"voiceover-note","Selected caption only"}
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
                        div {class:"voiceover-preview-heading",div {class:"context-help-heading",span {"Caption preview"} InfoHint {label:"Caption voiceover timing",text:"Starts at normal speed. If needed, speech speeds up only enough to fit—up to 20%. Voice clips match your captions’ start and end. Longer lines need more caption time or shorter text. Adds a new audio clip; existing audio is kept."}} span {"{transcript.segments.len()} clips · Matches caption length"}}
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
                } else {
                    if engine()=="voxcpm2" {
                        label {class:"voiceover-story-toggle",
                            input {r#type:"checkbox",aria_label:"Story narration",checked:story(),disabled:busy()||applying(),onchange:move |event|story.set(event.checked())}
                            span {"Story narration"}
                            InfoHint {label:"Story narration",text:"Keeps speech context between sentences and creates one audio clip with sentence timing guides. Guides include pauses. Drag media edges to snap to them; they do not appear in exports."}
                        }
                        if story() {
                            label {class:"voiceover-story-toggle",
                                input {r#type:"checkbox",aria_label:"Create captions",checked:create_captions(),disabled:busy()||applying(),onchange:move |event|create_captions.set(event.checked())}
                                span {"Create captions"}
                                InfoHint {label:"Story captions",text:"Adds sentence captions using the finished audio's sentence timing. Existing captions are kept. Word highlighting needs a separate word sync."}
                            }
                        }
                        if vox.needs_story_runtime() {
                            offline_pack_controls::OfflinePackControl {pack_id:"voxcpm2-story",enabled:open,
                                on_ready:move |ready|story_ready.set(ready)}
                        }
                    }
                    label {class:"voiceover-script-label voiceover-writing-area","Your script",
                        textarea {class:"app-text-field",aria_label:"Voiceover text",rows:"5",maxlength:"4000",value:"{text}",disabled:busy()||applying(),placeholder:"What would you like the narrator to say?",oninput:move |event|text.set(event.value())}}
                    div {class:"voiceover-script-meta",span {"Starts at {fmt_timeline_time(narration_position,true)}"} span {"{text().chars().count()} / 4,000"}}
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
                                else if generation_phase()=="retrying_cpu" {"GPU attempt stopped · Retrying on CPU…"}
                                else if generation_phase()=="verifying" {"Checking voice resources…"}
                                else if generation_phase()=="assembling" || generation_phase()=="complete" {"Assembling and validating voiceover…"}
                                else if section_total()>0 && section_completed()==0 {"Loading model and generating speech…"}
                                else if total()>0 {"Creating your voiceover…"}
                                else {"Preparing your voiceover…"}
                            }
                            span {class:"voiceover-generation-elapsed",role:"timer",aria_live:"off","{voiceover_elapsed(generation_elapsed())} elapsed"}
                        }
                        if !generation_device().is_empty(){p {class:"voiceover-generation-hint","{generation_device}"}}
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
                        if !applying() && engine()=="voxcpm2" {p {class:"voiceover-generation-hint","Long scripts and voice cloning can take several minutes."}}
                    }
                }
                if busy(){button {class:"secondary compact",onclick:move |_|{cancel.call(());open.set(false);},"Cancel generation"}}
                button {class:"secondary compact",disabled:applying()||(busy()&&request().is_empty()),onclick:move |_|open.set(false),if busy()||vox.installing(){"Continue editing"}else{"Close"}}
                button {class:"app-primary-action",disabled:busy()||applying()||(!ready_to_add()&&!ready),onclick:move |_|{
                    if ready_to_add(){error.set(String::new());busy.set(true);}else{start_generation.call(());}
                },if busy()||applying(){"Creating…"}else if ready_to_add(){"Add voiceover"}else{"Create voiceover"}}
            }
        }
    }
}
