use super::*;
use kelios_project::{OutputAspect,ReelsLayout};

#[component]
pub(super) fn ReelsControls(
    session:Signal<Option<EditorSessionInfo>>, busy:Signal<bool>, error:Signal<String>,
    can_undo:Signal<bool>,can_redo:Signal<bool>,
)->Element {
    let snapshot=session.read().clone();
    let Some(active)=snapshot else {return rsx! {};};
    if active.project.output_canvas.aspect!=OutputAspect::Portrait {return rsx! {};}
    let selected=active.project.output_canvas.reels;
    rsx! {div {class:"canvas-framing-controls",
        span {"Portrait layout"}
        div {class:"canvas-reels-options",role:"group",aria_label:"Portrait layout",
            for (layout,label) in [(ReelsLayout::Standard,"Standard"),(ReelsLayout::CameraTop,"Camera top"),(ReelsLayout::CameraBottom,"Camera bottom")] {
                button {r#type:"button",disabled:busy(),aria_pressed:selected==layout,
                    class:if selected==layout {"selected"}else{""},
                    onclick:move |_|submit_editor_edit(EditOperation::SetReelsLayout {layout},session,busy,error,can_undo,can_redo),
                    span {class:if layout==ReelsLayout::CameraBottom {"canvas-reels-diagram camera-bottom"}else{"canvas-reels-diagram"},aria_hidden:true,
                        if layout!=ReelsLayout::Standard {span {class:"canvas-reels-diagram-camera"}}
                        span {class:"canvas-reels-diagram-video"}
                    }
                    span {class:"canvas-reels-option-label","{label}"}
                }
            }
        }
        if !selected.is_standard() {
            p {class:"editor-panel-hint","Camera and video each fill half the frame. Without a visible camera, video fills the entire frame. Sources are center-cropped."}
            p {class:"editor-panel-hint","Follow Activity, background, and custom camera placement are paused in this layout. Choose Standard to restore them."}
        }
    }}
}

#[component]
pub(super) fn ReelsCamera(
    source:String,start:f64,end:f64,source_start:f64,source_duration:f64,
    top:bool,opacity:u16,playing:Signal<bool>,playhead_seconds:Signal<f64>,
)->Element {
    let y=if top {0}else{50};
    let alpha=f64::from(opacity)/1000.0;
    rsx! {div {class:"editor-reels-camera",style:"top:{y}%; opacity:{alpha};",
        video {
            key:"{source}",id:"editor-preview-camera",src:source,preload:"auto",muted:true,
            "data-timeline-start":"{start}","data-timeline-end":"{end}",
            "data-source-start":"{source_start}","data-source-duration":"{source_duration}",
            "data-duration":"{end-start}","data-playback-enabled":if playing(){"true"}else{"false"},
            onloadedmetadata:move |_| {
                if let Some(camera)=editor_preview_camera() {
                    let timeline=playhead_seconds().clamp(start,end);
                    camera.set_current_time(source_start+(timeline-start)*source_duration/(end-start).max(0.000_001));
                    if playing()&&!editor_replay_pending(){let _=camera.play();}
                    position_editor_camera_overlay();
                }
            }
        }
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};

    fn controls()->Element {
        let project=consume_context::<ProjectManifest>();
        let session=use_signal(||Some(EditorSessionInfo {project,output_path:"reels-fixture".into(),edit_revision:None,
            asset_paths:vec![],source_aspect_ratio:Some(16.0/9.0),recovery_notice:None}));
        let busy=use_signal(||false);let error=use_signal(String::new);
        let can_undo=use_signal(||false);let can_redo=use_signal(||false);
        rsx! {ReelsControls {session,busy,error,can_undo,can_redo}}
    }

    #[test]
    fn layout_choices_are_portrait_only_with_one_selected_mode() {
        for aspect in [OutputAspect::Source,OutputAspect::Wide,OutputAspect::Square,OutputAspect::Portrait] {
            let mut project=ProjectManifest::new("reels",2.0,30);
            project.output_canvas.aspect=aspect;project.output_canvas.reels=ReelsLayout::CameraBottom;
            let mut dom=VirtualDom::new(controls);dom.provide_root_context(project);
            let edits=dom.rebuild_to_vec();
            let selected=edits.edits.iter().filter_map(|edit|match edit {
                Mutation::SetAttribute {name:"aria-pressed",value:AttributeValue::Bool(value),..}=>Some(*value),_=>None,
            }).collect::<Vec<_>>();
            if aspect==OutputAspect::Portrait {assert_eq!(selected,vec![false,false,true]);}
            else {assert!(selected.is_empty());}
        }
    }

    fn camera()->Element {
        let playing=use_signal(||false);let playhead_seconds=use_signal(||0.0);
        rsx! {ReelsCamera {source:"camera.mp4".to_string(),start:1.0,end:2.0,
            source_start:0.5,source_duration:3.0,top:true,opacity:1000,playing,playhead_seconds}}
    }

    #[test]
    fn separate_camera_uses_existing_clock_attributes_not_a_new_timer() {
        let mut dom=VirtualDom::new(camera);let edits=dom.rebuild_to_vec();
        let text=|name:&str|edits.edits.iter().find_map(|edit|match edit {
            Mutation::SetAttribute {name:key,value:AttributeValue::Text(value),..} if *key==name=>Some(value.as_str()),_=>None,
        });
        assert_eq!(text("data-timeline-start"),Some("1"));
        assert_eq!(text("data-timeline-end"),Some("2"));
        assert_eq!(text("data-source-duration"),Some("3"));
        assert_eq!(text("data-playback-enabled"),Some("false"));
    }
}
