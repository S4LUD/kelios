use super::*;

#[path = "preview/transition_framing.rs"]
mod transition_framing;

#[derive(Clone,Copy)]
pub(super) struct TransitionActions {pub open:EventHandler<String>,pub target:Signal<String>}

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
        rsx! {TransitionPanel {session,selected_clip,busy,error,can_undo,can_redo}}
    }
    #[test]
    fn empty_panel_keeps_all_styles_browsable_without_dead_placement_controls() {
        use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};
        let mut dom=VirtualDom::new(empty_panel);
        let mutations=dom.rebuild_to_vec();
        assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,Mutation::NewEventListener {name,..} if name=="click")).count(),kelios_project::TransitionKind::ALL.len()+1+5);
        assert!(!mutations.edits.iter().any(|edit|matches!(edit,Mutation::SetAttribute {name:"disabled",value:AttributeValue::Bool(true),..})));
    }
    #[test]
    fn style_selection_builds_applicable_edits_and_none_removes_them() {
        let mut base=ProjectManifest::new("transition-click",12.0,30);
        base.add_recording_track(TrackKind::Screen,"screen.mp4");
        base.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:6_000_000}).unwrap();
        for kind in kelios_project::TransitionKind::ALL {
            let mut project=base.clone();
            project.apply_edit(transition_style_edit(&project,"clip-screen",kind.key()).unwrap()).unwrap();
            assert_eq!(project.tracks[0].clips[0].transition_out.unwrap().kind,kind);
            assert_eq!(project.tracks[0].clips[0].transition_out.unwrap().duration_ticks,2_000_000);
            assert_eq!(project.duration_ticks,base.duration_ticks);
            assert!(!project.tracks[0].clips[0].transition_out.unwrap().inserted);
            assert_eq!(project.assets,base.assets);
            project.apply_edit(transition_style_edit(&project,"clip-screen","none").unwrap()).unwrap();
            assert!(project.tracks[0].clips[0].transition_out.is_none());
        }
        assert!(transition_style_edit(&base,"clip-screen","unknown").is_err());
        for id in ["","missing",base.tracks[0].clips[1].id.as_str()] {assert!(transition_style_edit(&base,id,"fade").is_err());}
    }

    #[test]
    fn style_changes_only_the_chosen_cut_and_retains_speed_scaled_duration() {
        let mut project=ProjectManifest::new("cut-selection",12.0,30);
        project.add_recording_track(TrackKind::Screen,"source.mp4");
        for at in [8_000_000,4_000_000] {project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:at}).unwrap();}
        let selected=project.tracks[0].clips[1].id.clone();
        project.apply_edit(transition_style_edit(&project,&selected,"fade").unwrap()).unwrap();
        project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
        let before=project.clone();
        project.apply_edit(transition_style_edit(&project,&selected,"swipe_left").unwrap()).unwrap();
        let effect=project.tracks[0].clips[1].transition_out.unwrap();
        assert_eq!(effect.duration_ticks,1_000_000);
        assert_eq!(effect.speed_base_duration_ticks,Some(2_000_000));
        assert_eq!(project.duration_ticks,before.duration_ticks);
        assert!(project.tracks[0].clips[0].transition_out.is_none());
    }

    #[test]
    fn different_adjacent_video_sources_need_no_placement_settings() {
        let mut project=ProjectManifest::new("different-sources",4.0,30);
        project.add_recording_track(TrackKind::Screen,"first.mp4");
        let mut incoming=project.assets[0].clone();
        incoming.id="second-video".into();incoming.relative_path="second.mp4".into();
        project.assets.push(incoming);
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"second-video".into()}).unwrap();
        project.apply_edit(transition_style_edit(&project,"clip-screen","fade").unwrap()).unwrap();
        assert_eq!(project.tracks[0].clips[0].transition_out.unwrap().duration_ticks,2_000_000);
        assert_eq!(project.duration_ticks,8_000_000);
        assert_ne!(project.tracks[0].clips[0].asset_id,project.tracks[0].clips[1].asset_id);
    }

    #[test]
    fn two_second_default_stays_bounded_for_short_clips() {
        let mut project=ProjectManifest::new("short-transition",4.0,30);
        project.add_recording_track(TrackKind::Screen,"source.mp4");
        project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:2_000_000}).unwrap();
        project.apply_edit(transition_style_edit(&project,"clip-screen","fade").unwrap()).unwrap();
        let effect=project.tracks[0].clips[0].transition_out.unwrap();
        assert_eq!(effect.duration_ticks,1_000_000);
        assert_eq!(effect.speed_base_duration_ticks,Some(2_000_000));
        assert_eq!(project.duration_ticks,4_000_000);
    }

    #[test]
    fn transition_added_after_speed_change_inherits_baseline_duration_without_compounding() {
        let mut project=ProjectManifest::new("new-transition-speed",12.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:6_000_000}).unwrap();
        project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:3000}).unwrap();
        project.apply_edit(transition_style_edit(&project,"clip-screen","fade").unwrap()).unwrap();
        let effect=project.tracks[0].clips[0].transition_out.unwrap();
        assert_eq!(effect.duration_ticks,666_667);
        assert_eq!(effect.speed_base_duration_ticks,Some(2_000_000));
        project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:1000}).unwrap();
        assert_eq!(project.tracks[0].clips[0].transition_out.unwrap().duration_ticks,2_000_000);
    }

    #[test]
    fn restyling_converts_old_holds_without_replacing_saved_effect_duration() {
        for inserted in [true,false] {
            let mut project=ProjectManifest::new("saved-transition",6.0,30);
            project.add_recording_track(TrackKind::Screen,"screen.mp4");
            project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:3_000_000}).unwrap();
            project.apply_edit(EditOperation::SetTransition {clip_id:"clip-screen".into(),transition:Some(kelios_project::ClipTransition {
                kind:kelios_project::TransitionKind::Fade,duration_ticks:500_000,inserted,speed_base_duration_ticks:Some(500_000),
            })}).unwrap();
            let duration=project.duration_ticks;
            project.apply_edit(transition_style_edit(&project,"clip-screen","blur").unwrap()).unwrap();
            let effect=project.tracks[0].clips[0].transition_out.unwrap();
            assert_eq!(effect.duration_ticks,500_000);
            assert_eq!(effect.speed_base_duration_ticks,Some(500_000));
            assert!(!effect.inserted);
            assert_eq!(project.duration_ticks,if inserted {duration-500_000}else{duration});
        }
    }
}

#[component]
pub(super) fn TransitionPreview(project:ProjectManifest,asset_paths:Vec<EditorAssetPath>,error:Signal<String>)->Element {
    let fps=f64::from(project.frame_rate.numerator)/f64::from(project.frame_rate.denominator);
    let timebase=f64::from(project.timebase.ticks_per_second);
    let zoom_plan=project.timeline_auto_zoom();
    let clips=project.tracks.iter().find(|track|track.kind==TrackKind::Screen).map(|track|track.clips.as_slice()).unwrap_or_default();
    let cuts=clips.windows(2).filter_map(|pair|{
        let transition=pair[0].transition_out?;
        let from=asset_paths.iter().find(|asset|asset.asset_id==pair[0].asset_id)?;
        let to=asset_paths.iter().find(|asset|asset.asset_id==pair[1].asset_id)?;
        let frames=(transition.duration_ticks as f64/timebase*fps).round().max(1.0);
        Some(serde_json::json!({"id":format!("{}:{}",pair[0].id,pair[1].id),"kind":transition.kind,"inserted":transition.inserted,
            "at":if transition.inserted {(pair[0].timeline_start_ticks+pair[0].duration_ticks) as f64/timebase} else {pair[1].timeline_start_ticks as f64/timebase},"before":if transition.inserted {0.0} else {(frames/2.0).floor()/fps},"after":if transition.inserted {frames/fps} else {(frames-(frames/2.0).floor())/fps},
            "from":{"id":pair[0].id,"kind":project.assets.iter().find(|asset|asset.id==pair[0].asset_id).map(|asset|asset.kind),"src":editor_asset_source(&from.path),"start":pair[0].timeline_start_ticks as f64/timebase,
                "duration":pair[0].duration_ticks as f64/timebase,"source_start":pair[0].source_start_ticks as f64/timebase,
                "source_duration":pair[0].source_duration_ticks() as f64/timebase,"visual":pair[0].visual,
                "zoom":transition_framing::endpoint_zoom(&project,zoom_plan.as_ref(),&pair[0],false)},
            "to":{"id":pair[1].id,"kind":project.assets.iter().find(|asset|asset.id==pair[1].asset_id).map(|asset|asset.kind),"src":editor_asset_source(&to.path),"start":pair[1].timeline_start_ticks as f64/timebase,
                "duration":pair[1].duration_ticks as f64/timebase,"source_start":pair[1].source_start_ticks as f64/timebase,
                "source_duration":pair[1].source_duration_ticks() as f64/timebase,"visual":pair[1].visual,
                "zoom":transition_framing::endpoint_zoom(&project,zoom_plan.as_ref(),&pair[1],true)}}))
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
pub(super) fn TransitionPanel(session:Signal<Option<EditorSessionInfo>>,selected_clip:Signal<String>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>)->Element {
    let marker_target=try_consume_context::<TransitionActions>().map(|actions|actions.target);
    let target=move || {let selected=selected_clip();if selected.is_empty(){marker_target.map(|target|target()).unwrap_or_default()}else{selected}};
    let mut gallery_eval=use_signal(||None::<document::Eval>);
    use_effect(move ||{if gallery_eval.peek().is_none(){gallery_eval.set(Some(document::eval(&format!("{}\n{}",include_str!("../../../../assets/transition-effects.js"),include_str!("../../../../assets/transition-gallery.js")))));}});
    use_drop(move ||{if let Some(current)=*gallery_eval.peek(){let _=current.send(serde_json::json!({"stop":true}));}});
    let mut category=use_signal(||"all".to_string());
    let active=session.read();
    let track=active.as_ref().and_then(|active|active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen));
    let cuts=track.and_then(|track|active.as_ref()?.project.video_transition_cuts(&track.id).ok()).unwrap_or_default();
    let has_cut=cuts.iter().any(|cut|cut.from_clip_id==target());
    let saved=track.and_then(|track|track.clips.iter().find(|clip|clip.id==target())).and_then(|clip|clip.transition_out);
    let kind=saved.map_or("none",|transition|transition.kind.key());
    let apply=use_callback(move |value:String|{
        let operation={let active=session.read();active.as_ref().ok_or_else(||"Open a project first.".to_string())
            .and_then(|active|transition_style_edit(&active.project,&target(),&value))};
        match operation {
            Ok(operation)=>submit_editor_edit(operation,session,busy,error,can_undo,can_redo),
            Err(message)=>{let mut error=error;error.set(message);}
        }
    });
    rsx! {section {id:"editor-transition-title",class:"editor-transition-panel",tabindex:"-1",aria_label:"Transitions",
        if cuts.is_empty(){div {class:"editor-transition-empty",role:"status",
            lucide_dioxus::Scissors {size:18,stroke_width:2}
            div {strong {"Create a cut to get started"}p {"Split your main video or place two video clips next to each other. You can explore the styles below."}}
        }}
        if !cuts.is_empty()&&!has_cut {p {class:"editor-panel-hint",role:"status","Click + between two clips to choose a transition."}}
        div {class:"editor-transition-categories",role:"group",aria_label:"Transition categories",
            for (value,label) in [("all","All"),("blend","Blend"),("move","Move"),("wipe","Wipe"),("zoom","Zoom")] {
                button {r#type:"button",aria_pressed:category()==value,onclick:move |_|category.set(value.into()),"{label}"}
            }
        }
        div {class:"editor-transition-gallery",role:"group",aria_label:"Transition styles",
            for (value,label,description) in std::iter::once(("none","None","A clean, instant cut")).chain(kelios_project::TransitionKind::ALL.into_iter().map(|kind|(kind.key(),kind.label(),kind.description()))).filter(|(key,_,_)|category()=="all"||transition_category(key)==category()) {
                button {r#type:"button",class:if has_cut&&kind==value {"editor-transition-card selected"}else{"editor-transition-card"},aria_pressed:has_cut&&kind==value,disabled:busy(),onclick:move |_|{if has_cut {apply.call(value.into());}},
                    canvas {class:"editor-transition-example",width:"192",height:"116","data-transition-kind":value,aria_hidden:"true"}
                    div {class:"editor-transition-card-copy",strong {"{label}"}span {"{description}"}}
                    span {class:"editor-transition-selection",aria_hidden:"true",if has_cut&&kind==value {Check {size:14,stroke_width:2}}}
                }
            }
        }
    }}
}

fn transition_style_edit(project:&ProjectManifest,selected:&str,key:&str)->Result<EditOperation,String> {
    let track=project.tracks.iter().find(|track|track.kind==TrackKind::Screen).ok_or("Choose a video cut first.")?;
    let cut=project.video_transition_cuts(&track.id).map_err(|error|error.to_string())?.into_iter()
        .find(|cut|cut.from_clip_id==selected).ok_or("Click + between two clips first.")?;
    let transition=if key=="none" {None}else{
        let kind=serde_json::from_value::<kelios_project::TransitionKind>(serde_json::Value::String(key.into())).map_err(|_|"Unknown transition style.".to_string())?;
        let base=(u64::from(project.timebase.ticks_per_second)*2).max(1);
        let duration=project.duration_at_track_speed(base).map_err(|error|error.to_string())?;
        let mut effect=track.clips.iter().find(|clip|clip.id==cut.from_clip_id).and_then(|clip|clip.transition_out)
            .unwrap_or(kelios_project::ClipTransition {kind,duration_ticks:duration,inserted:false,speed_base_duration_ticks:Some(base)});
        effect.kind=kind;
        effect.inserted=false;
        Some(effect)
    };
    Ok(EditOperation::SetTransitions {scope:kelios_project::TransitionEditScope::Cut {track_id:cut.track_id,from_clip_id:cut.from_clip_id,to_clip_id:cut.to_clip_id},transition})
}

fn transition_category(key:&str)->&'static str {
    if key.starts_with("zoom")||key.starts_with("swirl"){"zoom"}
    else if key.starts_with("move")||key=="slide_left"{"move"}
    else if key.starts_with("swipe"){"wipe"}else{"blend"}
}
