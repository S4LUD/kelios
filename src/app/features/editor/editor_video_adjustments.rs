use super::*;
use kelios_project::{VideoAdjustmentProperty, VideoAdjustments};

#[derive(Clone,PartialEq)]
pub(super) struct ScopedAdjustmentDraft {pub scope:kelios_project::VideoFilterScope,pub settings:VideoAdjustments}
#[derive(Clone,Copy)]
pub(super) struct ScopedAdjustmentPreview {pub draft:Signal<Option<ScopedAdjustmentDraft>>}
fn preview_settings(scope:&kelios_project::VideoFilterScope,settings:VideoAdjustments,mut track:Signal<Option<VideoAdjustments>>,mut clip:Signal<Option<ScopedAdjustmentDraft>>) {
    if matches!(scope,kelios_project::VideoFilterScope::Track {..}) {track.set(Some(settings));clip.set(None);}
    else {track.set(None);clip.set(Some(ScopedAdjustmentDraft {scope:scope.clone(),settings}));}
}
pub(super) fn adjustment_config(settings:VideoAdjustments)->serde_json::Value {
    serde_json::json!({"enabled":!settings.neutral(),"lut":settings.lut(),"sharpness":f64::from(settings.sharpness)/200.0,
        "grain":f64::from(settings.grain)/100.0*0.10,"vignette":f64::from(settings.vignette)/100.0*0.85})
}

fn filter_presets()->[(&'static str,VideoAdjustments);6] {
    let neutral=VideoAdjustments::default();
    [("Original",neutral),
     ("Warm",VideoAdjustments {warmth:28,vibrance:10,..neutral}),
     ("Cool",VideoAdjustments {warmth:-28,contrast:8,..neutral}),
     ("Vivid",VideoAdjustments {vibrance:35,saturation:15,contrast:12,..neutral}),
     ("Soft",VideoAdjustments {contrast:-18,fade:12,highlights:-15,..neutral}),
     ("Black & White",VideoAdjustments {saturation:-100,contrast:12,..neutral})]
}
fn adjustment_group(property:VideoAdjustmentProperty)->&'static str {
    use VideoAdjustmentProperty::*;
    match property {Warmth|Tint=>"White Balance",Exposure|Brightness|Contrast|Highlights|Shadows=>"Tone",_=>"Creative"}
}

#[component]
pub(super) fn FilterPanel(session:Signal<Option<EditorSessionInfo>>,selected_clip:Signal<String>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>)->Element {
    let mode=use_signal(||"track".to_string());
    let scope=session.read().as_ref().and_then(|active| {
        let track=active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen)?;
        let scope=if mode()=="clip" {kelios_project::VideoFilterScope::Clip {track_id:track.id.clone(),clip_id:selected_clip()}}
            else {kelios_project::VideoFilterScope::Track {track_id:track.id.clone()}};
        active.project.scoped_video_adjustments(&scope).ok().map(|_|scope)
    });
    let saved=session.read().as_ref().and_then(|active|scope.as_ref().and_then(|scope|active.project.scoped_video_adjustments(scope).ok()));
    let thumbnail=session.read().as_ref().and_then(|active| {
        let track=active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen)?;
        let clip=track.clips.iter().find(|clip|clip.id==selected_clip()).or_else(||track.clips.first())?;
        active.asset_paths.iter().find(|path|path.asset_id==clip.asset_id)?.thumbnail_path.as_ref().map(|path|convert_file_src(path))
    });
    rsx! {section {class:"editor-filter-panel",
        label {"Apply filter to",SettingsSelect {aria_label:"Filter scope",selected:mode,disabled:busy(),options:vec![("track".into(),"Entire main video track".into()),("clip".into(),"Selected video clip".into())]}}
        p {class:"editor-panel-hint","Choose a look. Presets replace adjustments on this target only; fine-tune in Enhance."}
        if scope.is_none(){p {class:"editor-panel-hint","Select a main video clip to apply a filter."}}
        if saved.is_some_and(|settings|!filter_presets().iter().any(|(_,preset)|*preset==settings)){p {class:"editor-panel-hint","Current look: Custom · adjusted in Enhance"}}
        div {class:"editor-filter-grid",
            for (index,(name,settings)) in filter_presets().into_iter().enumerate() {
                button {r#type:"button",class:if saved==Some(settings){"editor-filter-card selected"}else{"editor-filter-card"},
                    aria_pressed:saved==Some(settings),disabled:busy()||scope.is_none(),title:"Apply {name}",
                    onclick:{let scope=scope.clone();move |_|{if let Some(scope)=scope.clone(){submit_editor_edit(EditOperation::SetScopedVideoAdjustments {scope,settings},session,busy,error,can_undo,can_redo);}}},
                    FilterSample {id:format!("editor-filter-sample-{index}"),source:thumbnail.clone(),settings}
                    span {"{name}"}
                    if saved==Some(settings){Check {class:"editor-filter-check",size:14}}
                }
            }
        }
        p {class:"editor-panel-hint","Samples show each preset on your source thumbnail. Clip adjustments run before whole-track adjustments. Original resets only the chosen target."}
    }}
}

#[component]
fn FilterSample(id:String,source:Option<String>,settings:VideoAdjustments)->Element {
    let mut evaluator=use_signal(||None::<document::Eval>);
    let canvas_id=id.clone();
    use_effect(use_reactive!(|(id,source,settings)|{
        let current=evaluator().unwrap_or_else(||{let current=document::eval(include_str!("../../../../assets/filter-samples.js"));evaluator.set(Some(current));current});
        let _=current.send(serde_json::json!({"id":id,"source":source,"lut":settings.lut()}));
    }));
    use_drop(move ||{if let Some(current)=evaluator(){let _=current.send(serde_json::json!({"stop":true}));}});
    rsx! {canvas {id:canvas_id, width:"192",height:"108",aria_hidden:"true"}}
}

#[component]
pub(super) fn VideoAdjustmentPreview(
    adjustments: VideoAdjustments,
    #[props(default)] clip_filters:std::collections::HashMap<String,VideoAdjustments>,
    error: Signal<String>,
) -> Element {
    let mut evaluator = use_signal(|| None::<document::Eval>);
    use_effect(use_reactive!(|(adjustments,clip_filters)| {
        let mut config=adjustment_config(adjustments);
        config["track_enabled"]=serde_json::Value::Bool(!adjustments.neutral());
        config["clip_filters"]=serde_json::to_value(clip_filters.iter().map(|(id,settings)|(id,adjustment_config(*settings))).collect::<std::collections::HashMap<_,_>>()).unwrap_or_default();
        config["enabled"]=serde_json::Value::Bool(!adjustments.neutral() || !clip_filters.is_empty());
        let current = evaluator();
        let current = current.unwrap_or_else(|| {
            let current = document::eval(include_str!("../../../../assets/video-adjustments.js"));
            evaluator.set(Some(current));
            current
        });
        if current.send(config).is_err() {
            let mut error = error;
            error.set(String::from(
                "Could not update the video adjustment preview. Reopen the editor and try again.",
            ));
        }
    }));
    use_drop(move || {
        if let Some(current) = evaluator() {
            let _ = current.send(serde_json::json!({ "stop": true }));
        }
    });
    use_future(move || async move {
        while evaluator().is_none() {
            sleep_ms(16).await;
        }
        let Some(mut current) = evaluator() else {
            return;
        };
        let mut error = error;
        while let Ok(message) = current.recv::<Option<String>>().await {
            if let Some(message) = message {
                error.set(message);
            }
        }
    });
    rsx! { canvas { id: "editor-preview-adjusted-frame", class: "editor-preview-adjusted-frame", aria_hidden: "true" } }
}

#[component]
pub(super) fn VideoAdjustmentPanel(
    session: Signal<Option<EditorSessionInfo>>,
    draft: Signal<Option<VideoAdjustments>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip:Signal<String>,
) -> Element {
    let mut draft = draft;
    let mut dragging = use_signal(|| false);
    let local_clip_draft=use_signal(||None::<ScopedAdjustmentDraft>);
    let mut clip_draft=try_consume_context::<ScopedAdjustmentPreview>().map_or(local_clip_draft,|context|context.draft);
    let mode=use_signal(||"track".to_string());
    let scope={let active=session.read();active.as_ref().and_then(|active| {
        let track=active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen)?;
        let scope=if mode()=="clip" {kelios_project::VideoFilterScope::Clip {track_id:track.id.clone(),clip_id:selected_clip()}}
            else {kelios_project::VideoFilterScope::Track {track_id:track.id.clone()}};
        active.project.scoped_video_adjustments(&scope).ok().map(|_|scope)
    })};
    let mut previous_scope=use_signal(||None::<kelios_project::VideoFilterScope>);
    let observed_scope=scope.clone();
    use_effect(use_reactive!(|(observed_scope,)|{
        if *previous_scope.peek()!=observed_scope {draft.set(None);clip_draft.set(None);dragging.set(false);previous_scope.set(observed_scope);}
    }));
    use_drop(move || {draft.set(None);clip_draft.set(None);});
    use_effect(move || {
        if !dragging() && draft().is_some() && editor_commands::editor_idle_revision().is_some() {
            draft.set(None);
        }
        if !dragging() && clip_draft().is_some() && editor_commands::editor_idle_revision().is_some(){clip_draft.set(None);}
    });
    let saved = session
        .read()
        .as_ref()
        .and_then(|active| scope.as_ref().and_then(|scope|active.project.scoped_video_adjustments(scope).ok()))
        .unwrap_or_default();
    let settings = if mode()=="track" {draft().unwrap_or(saved)}else{clip_draft().filter(|draft|Some(&draft.scope)==scope.as_ref()).map_or(saved,|draft|draft.settings)};
    rsx! {
        div { class: "editor-video-adjustments",
            label {"Apply adjustments to",SettingsSelect {aria_label:"Video adjustment scope",selected:mode,disabled:dragging(),
                options:vec![("track".into(),"Entire main video track".into()),("clip".into(),"Selected video clip".into())],
                on_change:move |_|{draft.set(None);clip_draft.set(None);}
            }}
            if scope.is_none(){p {class:"editor-panel-hint","Select a video clip on the main video track to adjust it."}}
            div { class: "editor-adjustment-toolbar",
            p { class: "editor-panel-hint", "Clip adjustments run first, then track adjustments. Camera and overlays are unchanged." }
            button { class: "editor-adjustment-reset-all", disabled: settings.neutral() || scope.is_none(),
                onclick:{let scope=scope.clone();move |_| {
                    if let Some(scope)=scope.clone(){dragging.set(false);preview_settings(&scope,VideoAdjustments::default(),draft,clip_draft);
                    submit_editor_edit(EditOperation::ResetScopedVideoAdjustments {scope}, session, busy, error, can_undo, can_redo);}
                }}, "Reset this scope"
            }
            }
            for group in ["White Balance","Tone","Creative"] {
            section {class:"editor-adjustment-group",
            div {class:"editor-adjustment-group-heading",h3 {"{group}"}
                button {r#type:"button",disabled:scope.is_none()||busy()||!VideoAdjustmentProperty::ALL.iter().any(|(property,_)|adjustment_group(*property)==group&&settings.get(*property)!=0),
                    onclick:{let scope=scope.clone();move |_|{if let Some(scope)=scope.clone(){let mut next=settings;for (property,_) in VideoAdjustmentProperty::ALL {if adjustment_group(property)==group{next.set(property,0);}}
                        submit_editor_edit(EditOperation::SetScopedVideoAdjustments {scope,settings:next},session,busy,error,can_undo,can_redo);
                    }}},"Reset"
                }
            }
            for (property, label) in VideoAdjustmentProperty::ALL.into_iter().filter(|(property,_)|adjustment_group(*property)==group) {
                {
                    let value = settings.get(property);
                    let unit=if property==VideoAdjustmentProperty::Exposure {50.0}else{1.0};
                    let numeric=f64::from(value)/unit;
                    let display = if property == VideoAdjustmentProperty::Exposure {
                        format!("{:+.2} EV", f64::from(value) / 50.0)
                    } else { format!("{value:+}") };
                    rsx! { label { class: "editor-video-adjustment",
                        div { class: "editor-video-adjustment-label",
                            span { "{label}" }
                            input {class:"editor-adjustment-number",r#type:"number",aria_label:"{label} value",title:"{display}",value:"{numeric}",
                                min:f64::from(property.minimum())/unit,max:100.0/unit,step:1.0/unit,disabled:scope.is_none(),
                                onchange:{let scope=scope.clone();move |event:Event<FormData>|{if let (Some(scope),Ok(number))=(scope.clone(),event.value().parse::<f64>()) {if number.is_finite(){
                                    let value=(number*unit).round().clamp(f64::from(property.minimum()),100.0) as i16;
                                    let mut next=settings;next.set(property,value);preview_settings(&scope,next,draft,clip_draft);
                                    submit_editor_edit(EditOperation::SetScopedVideoAdjustment {scope,property,value},session,busy,error,can_undo,can_redo);
                                }}}}
                            }
                            button { r#type: "button", title: "Reset {label}", aria_label: "Reset {label}", disabled: value == 0 || scope.is_none(),
                                onclick:{let scope=scope.clone();move |event| {
                                    event.prevent_default();
                                    if let Some(scope)=scope.clone(){let mut next=settings;
                                    next.set(property, 0); dragging.set(false); preview_settings(&scope,next,draft,clip_draft);
                                    submit_editor_edit(EditOperation::SetScopedVideoAdjustment {scope,property,value:0}, session, busy, error, can_undo, can_redo);}
                                }}, RotateCcw { size: 13, stroke_width: 2 }
                            }
                        }
                        SettingsSlider {
                            key:format!("video-adjustment-{scope:?}-{property:?}"),
                            class: "editor-adjustment-slider", aria_label: label.to_owned(),
                            min: f64::from(property.minimum()), max: 100.0, step: 1.0, value: f64::from(value), disabled: scope.is_none(),
                            oninput:{let scope=scope.clone();move |value:f64| {if let Some(scope)=scope.as_ref(){
                                let mut next=if matches!(scope,kelios_project::VideoFilterScope::Track {..}){draft().unwrap_or(settings)}else{clip_draft().map_or(settings,|draft|draft.settings)};
                                next.set(property,value.round() as i16);dragging.set(true);preview_settings(scope,next,draft,clip_draft);
                            }}},
                            oncommit:{let scope=scope.clone();move |value:f64| {dragging.set(false);if let Some(scope)=scope.clone(){
                                submit_editor_edit(EditOperation::SetScopedVideoAdjustment {scope,property,value:value.round() as i16},session,busy,error,can_undo,can_redo);
                            }}},
                        }
                    } }
                }
            }
            }
            }
        }
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

    #[test]
    fn presets_are_distinct_valid_color_only_and_groups_cover_all_controls() {
        let presets=filter_presets();
        assert!(presets[0].1.neutral());
        for (index,(_,settings)) in presets.iter().enumerate(){
            assert!(settings.valid());
            assert_eq!((settings.sharpness,settings.grain,settings.vignette),(0,0,0));
            assert!(!presets[..index].iter().any(|(_,other)|other==settings));
        }
        assert_eq!(VideoAdjustmentProperty::ALL.iter().filter(|(property,_)|adjustment_group(*property)=="White Balance").count(),2);
        assert_eq!(VideoAdjustmentProperty::ALL.iter().filter(|(property,_)|adjustment_group(*property)=="Tone").count(),5);
        assert_eq!(VideoAdjustmentProperty::ALL.iter().filter(|(property,_)|adjustment_group(*property)=="Creative").count(),6);
    }

    fn panel_fixture()->Element {
        let session=use_signal(||None::<EditorSessionInfo>);
        let draft=use_signal(||None::<VideoAdjustments>);
        let busy=use_signal(||false);
        let error=use_signal(String::new);
        let can_undo=use_signal(||false);
        let can_redo=use_signal(||false);
        let selected_clip=use_signal(String::new);
        rsx! {VideoAdjustmentPanel {session,draft,busy,error,can_undo,can_redo,selected_clip}}
    }

    #[test]
    fn every_adjustment_slider_renders_immediately() {
        use dioxus::dioxus_core::{Mutation,VirtualDom};
        let mut dom=VirtualDom::new(panel_fixture);
        let mutations=dom.rebuild_to_vec();
        let inputs=mutations.edits.iter().filter(|edit|matches!(edit,Mutation::NewEventListener {name,..} if name=="input")).count();
        assert_eq!(inputs,VideoAdjustmentProperty::ALL.len());
    }
}
