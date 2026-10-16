use super::*;

#[derive(Clone,Copy)]
pub(super) struct TransitionActions {pub open:EventHandler<String>}

#[cfg(test)]
mod panel_tests {
    use super::*;
    fn empty_panel()->Element {
        let session=use_signal(||None::<EditorSessionInfo>);
        let selected_clip=use_signal(String::new);
        let busy=use_signal(||false);
        let error=use_signal(String::new);
        let can_undo=use_signal(||false);
        let can_redo=use_signal(||false);
        let playing=use_signal(||false);
        let playhead_seconds=use_signal(||0.0);
        rsx! {TransitionPanel {session,selected_clip,busy,error,can_undo,can_redo,playing,playhead_seconds}}
    }
    #[test]
    fn empty_panel_keeps_all_styles_browsable_without_dead_placement_controls() {
        use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};
        let mut dom=VirtualDom::new(empty_panel);
        let mutations=dom.rebuild_to_vec();
        assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,Mutation::NewEventListener {name,..} if name=="click")).count(),kelios_project::TransitionKind::ALL.len()+1+5);
        assert!(!mutations.edits.iter().any(|edit|matches!(edit,Mutation::SetAttribute {name:"disabled",value:AttributeValue::Bool(true),..})));
    }
}

#[component]
pub(super) fn TransitionPreview(project:ProjectManifest,asset_paths:Vec<EditorAssetPath>,error:Signal<String>)->Element {
    let fps=f64::from(project.frame_rate.numerator)/f64::from(project.frame_rate.denominator);
    let timebase=f64::from(project.timebase.ticks_per_second);
    let clips=project.tracks.iter().find(|track|track.kind==TrackKind::Screen).map(|track|track.clips.as_slice()).unwrap_or_default();
    let cuts=clips.windows(2).filter_map(|pair|{
        let transition=pair[0].transition_out?;
        let from=asset_paths.iter().find(|asset|asset.asset_id==pair[0].asset_id)?;
        let to=asset_paths.iter().find(|asset|asset.asset_id==pair[1].asset_id)?;
        let frames=(transition.duration_ticks as f64/timebase*fps).round().max(1.0);
        Some(serde_json::json!({"id":format!("{}:{}",pair[0].id,pair[1].id),"kind":transition.kind,
            "at":pair[1].timeline_start_ticks as f64/timebase,"before":(frames/2.0).floor()/fps,"after":(frames-(frames/2.0).floor())/fps,
            "from":{"id":pair[0].id,"src":editor_asset_source(&from.path),"start":pair[0].timeline_start_ticks as f64/timebase,
                "duration":pair[0].duration_ticks as f64/timebase,"source_start":pair[0].source_start_ticks as f64/timebase,
                "source_duration":pair[0].source_duration_ticks() as f64/timebase,"visual":pair[0].visual},
            "to":{"id":pair[1].id,"src":editor_asset_source(&to.path),"start":pair[1].timeline_start_ticks as f64/timebase,
                "duration":pair[1].duration_ticks as f64/timebase,"source_start":pair[1].source_start_ticks as f64/timebase,
                "source_duration":pair[1].source_duration_ticks() as f64/timebase,"visual":pair[1].visual}}))
    }).collect::<Vec<_>>();
    let config=serde_json::json!({"cuts":cuts,"fps":fps});
    let mut evaluator=use_signal(||None::<document::Eval>);
    use_effect(use_reactive!(|(config,)|{
        let current=*evaluator.peek();
        let current=current.unwrap_or_else(||{let current=document::eval(&format!("{}\n{}",include_str!("../../../../assets/transition-effects.js"),include_str!("../../../../assets/editor-transitions.js")));evaluator.set(Some(current));current});
        let _=current.send(config);
    }));
    use_drop(move ||{if let Some(current)=*evaluator.peek(){let _=current.send(serde_json::json!({"stop":true}));}});
    use_future(move ||async move {
        while evaluator.peek().is_none(){sleep_ms(16).await;}
        let current=*evaluator.peek();
        if let Some(mut current)=current{while let Ok(message)=current.recv::<String>().await{let mut error=error;error.set(message);}}
    });
    rsx! {canvas {id:"editor-preview-transition",class:"editor-preview-transition",aria_hidden:"true"}
        span {id:"editor-transition-status",class:"editor-transition-status",role:"status",style:"display:none","Loading transition preview…"}}
}

#[component]
pub(super) fn TransitionPanel(session:Signal<Option<EditorSessionInfo>>,selected_clip:Signal<String>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,mut playing:Signal<bool>,mut playhead_seconds:Signal<f64>)->Element {
    let mut gallery_eval=use_signal(||None::<document::Eval>);
    use_effect(move ||{if gallery_eval.peek().is_none(){gallery_eval.set(Some(document::eval(&format!("{}\n{}",include_str!("../../../../assets/transition-effects.js"),include_str!("../../../../assets/transition-gallery.js")))));}});
    use_drop(move ||{if let Some(current)=*gallery_eval.peek(){let _=current.send(serde_json::json!({"stop":true}));}});
    let mut category=use_signal(||"all".to_string());
    let mode=use_signal(||"cut".to_string());
    let mut kind=use_signal(||"none".to_string());
    let mut duration=use_signal(||"300".to_string());
    let mut chosen_cut=use_signal(String::new);
    let mut previous_selection=use_signal(String::new);
    use_effect(move ||{let selected=selected_clip();if *previous_selection.peek()!=selected{chosen_cut.set(selected.clone());previous_selection.set(selected);}});
    let active=session.read();
    let track=active.as_ref().and_then(|active|active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen));
    let cuts=track.and_then(|track|active.as_ref()?.project.video_transition_cuts(&track.id).ok()).unwrap_or_default();
    let scope=track.and_then(|track|{
        if mode()=="all" {(!cuts.is_empty()).then(||kelios_project::TransitionEditScope::AllCuts {track_id:track.id.clone()})}
        else {cuts.iter().find(|cut|cut.from_clip_id==chosen_cut()).map(|cut|kelios_project::TransitionEditScope::Cut {track_id:cut.track_id.clone(),from_clip_id:cut.from_clip_id.clone(),to_clip_id:cut.to_clip_id.clone()})}
    });
    let ticks=active.as_ref().map_or(1_000_000,|active|active.project.timebase.ticks_per_second);
    let mut previous_scope=use_signal(||None::<kelios_project::TransitionEditScope>);
    let mut previous_saved=use_signal(||None::<kelios_project::ClipTransition>);
    let observed_scope=scope.clone();
    let saved_id=if mode()=="all" {cuts.first().map(|cut|cut.from_clip_id.clone()).unwrap_or_default()}else{chosen_cut()};
    let saved=track.and_then(|track|track.clips.iter().find(|clip|clip.id==saved_id)).and_then(|clip|clip.transition_out);
    use_effect(use_reactive!(|(observed_scope,saved)|{
        if *previous_scope.peek()!=observed_scope || *previous_saved.peek()!=saved {
            previous_scope.set(observed_scope);
            previous_saved.set(saved);
            kind.set(saved.map_or("none",|transition|transition.kind.key()).to_string());
            duration.set(saved.map_or(300,|transition|(transition.duration_ticks.saturating_mul(1000)+u64::from(ticks)/2)/u64::from(ticks)).to_string());
        }
    }));
    let valid_duration=duration().parse::<u64>().ok().filter(|value|*value>=50 && *value<=10_000);
    let preview_at=cuts.iter().find(|cut|mode()=="all"||cut.from_clip_id==chosen_cut()).map(|cut|(cut.at_ticks as f64/f64::from(ticks)-saved.map_or(0.6,|transition|(transition.duration_ticks as f64/f64::from(ticks)/2.0+0.2).max(0.6))).max(0.0));
    let mixed=mode()=="all"&&track.is_some_and(|track|{
        let values=cuts.iter().filter_map(|cut|track.clips.iter().find(|clip|clip.id==cut.from_clip_id)).map(|clip|clip.transition_out).collect::<Vec<_>>();
        values.windows(2).any(|pair|pair[0]!=pair[1])
    });
    rsx! {section {class:"editor-transition-panel",
        p {id:"editor-transition-title",class:"editor-transition-intro",tabindex:"-1","Choose how one clip flows into the next."}
        if cuts.is_empty(){div {class:"editor-transition-empty",role:"status",
            lucide_dioxus::Scissors {size:18,stroke_width:2}
            div {strong {"Create a cut to get started"}p {"Split your main video or place two video clips next to each other. You can explore the styles below."}}
        }}
        div {class:"editor-transition-categories",role:"group",aria_label:"Transition categories",
            for (value,label) in [("all","All"),("blend","Blend"),("move","Move"),("wipe","Wipe"),("zoom","Zoom")] {
                button {r#type:"button",aria_pressed:category()==value,onclick:move |_|category.set(value.into()),"{label}"}
            }
        }
        div {class:"editor-transition-gallery",role:"group",aria_label:"Transition styles",
            for (value,label,description) in std::iter::once(("none","None","A clean, instant cut")).chain(kelios_project::TransitionKind::ALL.into_iter().map(|kind|(kind.key(),kind.label(),kind.description()))).filter(|(key,_,_)|category()=="all"||transition_category(key)==category()) {
                button {r#type:"button",class:if kind()==value {"editor-transition-card selected"}else{"editor-transition-card"},aria_pressed:kind()==value,disabled:busy(),onclick:move |_|kind.set(value.into()),
                    canvas {class:"editor-transition-example",width:"192",height:"116","data-transition-kind":value,aria_hidden:"true"}
                    div {class:"editor-transition-card-copy",strong {"{label}"}span {"{description}"}}
                    span {class:"editor-transition-selection",aria_hidden:"true",if kind()==value {Check {size:14,stroke_width:2}}}
                }
            }
        }
        if !cuts.is_empty(){div {class:"editor-transition-settings",
            h3 {"Placement"}
            label {"Apply to",SettingsSelect {aria_label:"Transition scope",selected:mode,disabled:busy(),options:vec![("cut".into(),"One cut".into()),("all".into(),"All video cuts".into())]}}
            if mode()=="cut" {label {"Video cut",SettingsSelect {aria_label:"Video cut",selected:chosen_cut,disabled:busy(),unavailable_label:String::from("Choose a cut"),
                options:cuts.iter().enumerate().map(|(index,cut)|(cut.from_clip_id.clone(),format!("Cut {} · {}",index+1,fmt_timeline_time(cut.at_ticks as f64/f64::from(ticks),true)))).collect::<Vec<_>>()}}}
            if mixed {p {class:"editor-panel-hint","Cuts have different settings. Applying replaces all eligible cuts."}}
            if kind()!="none" {label {class:"editor-transition-duration","Duration",div {input {aria_label:"Transition duration in milliseconds",r#type:"number",min:"50",max:"10000",step:"10",value:"{duration}",disabled:busy(),oninput:move |event|duration.set(event.value())}span {"ms"}}}
                if valid_duration.is_none(){p {class:"editor-transition-validation",role:"status","Enter a duration from 50 to 10,000 ms."}}
                p {class:"editor-panel-hint","Automatically fitted to each cut. Clip timing and audio stay unchanged."}
            }
        }}
        if scope.is_none()&&!cuts.is_empty(){p {class:"editor-panel-hint","Choose a video cut above to apply your selection."}}
        if !cuts.is_empty(){div {class:"editor-transition-actions",
        button {r#type:"button",class:"secondary",disabled:busy()||preview_at.is_none(),title:"Preview the saved transition. Apply your selection first.",onclick:move |_|{if let Some(at)=preview_at{playhead_seconds.set(at);playing.set(true);}},"Preview applied cut"}
        button {class:"app-primary-action",disabled:busy()||scope.is_none()||(kind()!="none"&&valid_duration.is_none()),
            onclick:move |_|{if let Some(scope)=scope.clone(){
                let transition=match kind().as_str(){"none"=>None,value=>{
                    let Ok(transition_kind)=serde_json::from_value::<kelios_project::TransitionKind>(serde_json::Value::String(value.into())) else {let mut error=error;error.set("Unknown transition style. Reopen the panel.".into());return;};
                    Some(kelios_project::ClipTransition {kind:transition_kind,duration_ticks:valid_duration.unwrap_or(300).saturating_mul(u64::from(ticks))/1000})
                }};
                submit_editor_edit(EditOperation::SetTransitions {scope,transition},session,busy,error,can_undo,can_redo);
            }},if kind()=="none" {"Remove transition"}else{"Apply transition"}}
        }}
    }}
}

fn transition_category(key:&str)->&'static str {
    if key.starts_with("zoom")||key.starts_with("swirl"){"zoom"}
    else if key.starts_with("move")||key=="slide_left"{"move"}
    else if key.starts_with("swipe")||key=="erase"{"wipe"}else{"blend"}
}
