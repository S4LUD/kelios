use super::*;

#[derive(Clone,Copy)]
pub(super) struct PauseActions {pub edit:Signal<Option<String>>}
fn seconds_text(ticks:u64,timebase:u32)->String {format!("{:.6}",ticks as f64/f64::from(timebase.max(1))).trim_end_matches('0').trim_end_matches('.').to_owned()}

#[component]
pub(super) fn TimelinePauses(project:ProjectManifest,session:Signal<Option<EditorSessionInfo>>,busy:Signal<bool>,
    error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,mut playing:Signal<bool>,
    mut playhead_seconds:Signal<f64>,mut edit:Signal<Option<String>>) -> Element {
    let mut id=use_signal(String::new);let mut position=use_signal(String::new);let mut duration=use_signal(String::new);
    let mut form_error=use_signal(String::new);let mut saving=use_signal(||false);
    let ticks=f64::from(project.timebase.ticks_per_second.max(1));
    use_effect(move || {
        let Some(request)=edit()else{return;};
        let active=session.peek();let Some(active)=active.as_ref()else{return;};
        let at=(playhead_seconds.peek().max(0.0)*f64::from(active.project.timebase.ticks_per_second)) as u64;
        let existing=active.project.timeline_pauses.iter().find(|pause|pause.id==request)
            .or_else(||request.is_empty().then(||active.project.timeline_pauses.iter().find(|pause|pause.at_ticks==at)).flatten());
        if let Some(pause)=existing {id.set(pause.id.clone());position.set(seconds_text(pause.at_ticks,active.project.timebase.ticks_per_second));
            duration.set(format!("{:.3}",pause.duration_ticks as f64/f64::from(active.project.timebase.ticks_per_second)));}
        else {id.set(format!("pause-{}-{}",js_sys::Date::now() as u64,(js_sys::Math::random()*u32::MAX as f64) as u32));
            position.set(seconds_text(at,active.project.timebase.ticks_per_second));duration.set("1.000".into());}
        form_error.set(String::new());playing.set(false);pause_media();
    });
    use_effect(move || {let show=edit().is_some();let _=document::eval(&format!("requestAnimationFrame(()=>{{const d=document.getElementById('timeline-pause-dialog');if(d){{if({show}&&!d.open)d.showModal();else if(!{show}&&d.open)d.close();}}}});"));});
    let save=use_callback(move |operation:EditOperation| {
        if busy()||saving()||editor_commands::editor_edits_pending(){return;}
        let Some(owner)=session.peek().clone()else{return;};
        let mut expected=owner.project.clone();
        if let Err(message)=expected.apply_edit(operation.clone()){form_error.set(message.to_string());return;}
        let expected=expected.timeline_pauses;
        saving.set(true);form_error.set(String::new());playing.set(false);pause_media();
        submit_editor_edit(operation,session,busy,error,can_undo,can_redo);
        spawn(async move {
            let _guard=editor_commands::wait_for_editor_edits().await;
            if saving.try_read().is_err(){return;}
            let current=session.peek();
            if let Some(current)=current.as_ref().filter(|current|current.output_path==owner.output_path&&current.native_session_id()==owner.native_session_id()) {
                if current.project.timeline_pauses==expected {edit.set(None);request_pause_seek();}
                else {form_error.set(if error.peek().is_empty(){"Could not save the pause. Try again.".into()}else{error.peek().clone()});}
            }else{edit.set(None);}
            saving.set(false);
        });
    });
    let at=caption_timeline::parse_caption_time(&position(),ticks);
    let length=caption_timeline::parse_caption_time(&duration(),ticks);
    let timing_error=if at.is_none()||length.is_none(){Some("Enter a valid time and duration.")}
        else if at.unwrap()>project.duration_ticks {Some("Position must be within the timeline.")}
        else if length==Some(0){Some("Duration must be greater than zero.")}else{None};
    let map=TimelineTimeMap::new(&project);
    rsx! {
        if !project.timeline_pauses.is_empty() {
            div {class:"timeline-track-label timeline-pause-label",title:"Timeline pauses",Pause {size:13}
                span {id:"timeline-pause-status",class:"timeline-pause-status",role:"status",aria_label:"Pause time remaining",aria_live:"off"}}
            div {class:"timeline-pause-row",aria_label:"Timeline pauses",
                for pause in &project.timeline_pauses {
                    button {r#type:"button",key:"{pause.id}",class:"timeline-pause-marker",style:format!("left:{:.8}%;",map.percent(pause.at_ticks)),
                        aria_label:format!("Pause at {} for {:.3} seconds",fmt_timeline_time(pause.at_ticks as f64/ticks,true),pause.duration_ticks as f64/ticks),
                        title:format!("Pause · {:.3}s",pause.duration_ticks as f64/ticks),disabled:busy()||saving(),
                        onclick:{let pause=pause.clone();move |event|{event.stop_propagation();playing.set(false);pause_media();request_pause_seek();
                            playhead_seconds.set(pause.at_ticks as f64/ticks);edit.set(Some(pause.id.clone()));}},
                        Pause {size:11} span {{format!("{:.2}s",pause.duration_ticks as f64/ticks)}}
                    }
                }
                span {class:"timeline-playhead-segment",aria_hidden:"true"}
            }
            div {class:"timeline-add-spacer timeline-pause-spacer",aria_hidden:"true"}
        }
        AppDialog {id:"timeline-pause-dialog",title:"Timeline pause",close_disabled:saving(),on_close:move |_|edit.set(None),
            div {class:"app-dialog-body",
                label {"Position (seconds)",input {class:"app-text-field",aria_label:"Pause position",value:position(),disabled:saving(),placeholder:"00:10.000",oninput:move |event|position.set(event.value())}}
                label {"Duration (seconds)",input {class:"app-text-field",aria_label:"Pause duration",value:duration(),disabled:saving(),inputmode:"decimal",oninput:move |event|duration.set(event.value())}}
                if let Some(message)=timing_error {p {class:"editor-caption-form-error",role:"status","{message}"}}
                if !form_error().is_empty(){p {class:"editor-caption-form-error",role:"alert","{form_error}"}}
            }
            footer {
                if project.timeline_pauses.iter().any(|pause|pause.id==id()) {
                    button {class:"secondary compact",disabled:saving()||busy(),onclick:move |_|save.call(EditOperation::RemoveTimelinePause{id:id()}),"Remove pause"}
                }
                button {class:"secondary compact",disabled:saving(),onclick:move |_|edit.set(None),"Cancel"}
                button {class:"app-primary-action",disabled:saving()||busy()||timing_error.is_some(),onclick:move |_|{
                    if let Some((at_ticks,duration_ticks))=caption_timeline::parse_caption_time(&position(),ticks).zip(caption_timeline::parse_caption_time(&duration(),ticks)) {
                        save.call(EditOperation::SetTimelinePause{pause:kelios_project::TimelinePause{id:id(),at_ticks,duration_ticks}});
                    }
                },if saving(){"Saving…"}else{"Save pause"}}
            }
        }
    }
}
