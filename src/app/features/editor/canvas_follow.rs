use super::*;
use kelios_project::{CanvasFit,CanvasFollowMode,CanvasFollowSettings,OutputAspect,TrackKind};

#[component]
pub(super) fn FollowControls(
    session:Signal<Option<EditorSessionInfo>>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,
) -> Element {
    let snapshot=session.read().clone();
    let Some(active)=snapshot else {return rsx! {};};
    if active.project.output_canvas.aspect!=OutputAspect::Portrait || active.project.output_canvas.framing.fit!=CanvasFit::Fill {return rsx! {};}
    let mode=active.project.canvas_follow.as_ref().map(|plan|plan.settings.mode);
    let supported=active.project.canvas_follow_supported(CanvasFollowMode::Smart);
    let aspect=active.source_aspect_ratio.filter(|value|value.is_finite()&&*value>=0.1&&*value<=64.0);
    let source_aspect_milli=aspect.map(|aspect|(aspect*1000.0).round() as u32)
        .or_else(||active.project.canvas_follow.as_ref().map(|plan|plan.settings.source_aspect_milli));
    rsx! {div {class:"canvas-follow-controls",
        span {"Follow activity"}
        div {class:"canvas-follow-modes",role:"group",aria_label:"Follow recorded activity",
            for (choice,label) in [(None,"Off"),(Some(CanvasFollowMode::Mouse),"Mouse"),(Some(CanvasFollowMode::Typing),"Typing"),(Some(CanvasFollowMode::Smart),"Smart")] {
                button {r#type:"button",class:if mode==choice {"selected"}else{""},aria_pressed:mode==choice,
                    disabled:busy()||choice.is_some_and(|value|source_aspect_milli.is_none()||!active.project.canvas_follow_supported(value)),
                    onclick:move |_|submit_editor_edit(EditOperation::SetCanvasFollow {settings:choice.map(|mode|CanvasFollowSettings {mode,source_aspect_milli:source_aspect_milli.unwrap_or(0)})},
                        session,busy,error,can_undo,can_redo),"{label}"
                }
            }
        }
        if supported && source_aspect_milli.is_none() {
            p {class:"editor-panel-hint","Recording dimensions are unavailable. Reopen or restore the original recording before enabling Follow Activity."}
        } else if supported {
            p {class:"editor-panel-hint","Follows recorded Kelios activity—not your live mouse. Smart prioritizes typing, then mouse movement, and holds when idle."}
        } else {
            p {class:"editor-panel-hint","Requires original Kelios recording clips with mouse or typing-position data. Imported videos without that data use manual framing."}
        }
        if mode.is_some_and(|value|matches!(value,CanvasFollowMode::Typing|CanvasFollowMode::Smart)) {
            if let Some(note)=typing_tracking_note(&active.project) {
                p {class:"editor-panel-hint",role:"status","{note}"}
            }
        }
        p {class:"editor-panel-hint","Typing depends on recorded caret support; otherwise it follows the recorded typing-pointer position. Smart Zoom is suspended while following; its saved settings are kept. Other imported clips keep their manual position."}
    }}
}

fn typing_tracking_note(project:&ProjectManifest)->Option<&'static str> {
    use kelios_project::InteractionKind;
    let caret=project.interactions.iter().any(|event|event.kind==InteractionKind::CaretActivity);
    let fallback=project.interactions.iter().any(|event|event.kind==InteractionKind::TypingActivity);
    match (caret,fallback) {
        (false,true)=>Some("Caret positions were unavailable in this recording. Typing follows the recorded mouse position, so a stationary mouse cannot follow moving text."),
        (true,true)=>Some("Some typing has no recorded caret position and uses the recorded mouse position instead."),
        (false,false)=>Some("This recording has no typing-position data. Smart can follow recorded mouse activity only."),
        (true,false)=>None,
    }
}

#[component]
pub(super) fn FollowPreview(project:ProjectManifest,owner:String) -> Element {
    let config=use_memo(use_reactive!(|(project,owner)| {
        let tps=f64::from(project.timebase.ticks_per_second);
        let fps=f64::from(project.frame_rate.numerator)/f64::from(project.frame_rate.denominator);
        let clips=project.tracks.iter().find(|track|track.kind==TrackKind::Screen).map(|track|track.clips.iter().map(|clip| {
            let frames=clip.transition_out.filter(|effect|!effect.inserted).map_or(0.0,|effect|(effect.duration_ticks as f64/tps*fps).round().max(1.0));
            serde_json::json!({"id":clip.id,"asset":clip.asset_id,"start":clip.timeline_start_ticks,"duration":clip.duration_ticks,
                "source_start":clip.source_start_ticks,"source_duration":clip.source_duration_ticks(),
                "scale":clip.visual.scale_milli,"x":clip.visual.position_x_milli,"y":clip.visual.position_y_milli,
                "before":((frames/2.0).floor()/fps*tps).round(),"after":((frames-(frames/2.0).floor())/fps*tps).round()})
        }).collect::<Vec<_>>()).unwrap_or_default();
        serde_json::json!({"enabled":project.canvas_follow_active(),"plan":project.canvas_follow,"clips":clips,"tps":project.timebase.ticks_per_second,"owner":owner,"view_aspect":project.canvas_follow_view_aspect()})
    }));
    let mut evaluator=use_signal(||None::<document::Eval>);
    use_effect(move || {
        let current=evaluator().unwrap_or_else(|| {
            let current=document::eval(include_str!("../../../../assets/canvas-follow.js"));evaluator.set(Some(current));current
        });
        let _=current.send(config());
    });
    use_drop(move ||{if let Some(current)=evaluator(){let _=current.send(serde_json::json!({"stop":true}));}});
    rsx! {}
}

/// Called by the existing playback clock/layout, never a second RAF loop.
pub(super) fn update_follow_preview(seconds:f64) {
    let Some(root)=web_sys::window().and_then(|window|window.document()).and_then(|document|document.get_element_by_id("editor-video-preview")) else {return;};
    let Ok(function)=js_sys::Reflect::get(root.as_ref(),&JsValue::from_str("keliosFollowAt")) else {return;};
    if let Some(function)=function.dyn_ref::<js_sys::Function>() {let _=function.call1(root.as_ref(),&JsValue::from_f64(seconds));}
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};
    use kelios_project::{InteractionEvent,InteractionKind,CursorAppearance};

    #[test]
    fn typing_support_note_distinguishes_missing_fallback_mixed_and_caret_only_recordings() {
        let mut project=ProjectManifest::new("typing-support",5.0,30);
        assert!(typing_tracking_note(&project).unwrap().contains("no typing-position data"));
        project.interactions.push(InteractionEvent {at_ticks:0,kind:InteractionKind::TypingActivity,x:5000,y:5000,cursor:CursorAppearance::IBeam});
        assert!(typing_tracking_note(&project).unwrap().contains("stationary mouse"));
        project.interactions.push(InteractionEvent {at_ticks:1,kind:InteractionKind::CaretActivity,x:6000,y:5000,cursor:CursorAppearance::IBeam});
        assert!(typing_tracking_note(&project).unwrap().contains("Some typing"));
        project.interactions.remove(0);
        assert!(typing_tracking_note(&project).is_none());
    }

    fn fixture()->Element {
        let project=consume_context::<ProjectManifest>();
        let session=use_signal(||Some(EditorSessionInfo {project,output_path:"fixture".into(),edit_revision:None,
            asset_paths:vec![],source_aspect_ratio:Some(16.0/9.0),recovery_notice:None}));
        let busy=use_signal(||false);let error=use_signal(String::new);
        let can_undo=use_signal(||false);let can_redo=use_signal(||false);
        rsx! {FollowControls {session,busy,error,can_undo,can_redo}}
    }

    fn disabled_choices(project:ProjectManifest)->Vec<bool> {
        let mut dom=VirtualDom::new(fixture);dom.provide_root_context(project);
        dom.rebuild_to_vec().edits.iter().filter_map(|edit|match edit {
            Mutation::SetAttribute {name:"disabled",value:AttributeValue::Bool(value),..}=>Some(*value),_=>None,
        }).collect()
    }

    #[test]
    fn follow_is_canvas_only_and_enables_only_modes_with_recorded_metadata() {
        let mut project=ProjectManifest::new("fixture",5.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        assert!(disabled_choices(project.clone()).is_empty());
        project.output_canvas.aspect=OutputAspect::Portrait;
        assert!(disabled_choices(project.clone()).is_empty());
        project.output_canvas.framing.fit=CanvasFit::Fill;
        assert_eq!(disabled_choices(project.clone()),vec![false,true,true,true]);
        project.interactions.push(InteractionEvent {at_ticks:0,kind:InteractionKind::CursorMove,x:5000,y:5000,cursor:CursorAppearance::Arrow});
        assert_eq!(disabled_choices(project.clone()),vec![false,false,true,false]);
        project.interactions[0].kind=InteractionKind::CaretActivity;
        assert_eq!(disabled_choices(project.clone()),vec![false,true,false,false]);
        project.recording_source_asset_id=None;
        assert_eq!(disabled_choices(project),vec![false,true,true,true]);
    }
}
