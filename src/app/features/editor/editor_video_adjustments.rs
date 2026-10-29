use super::*;
use kelios_project::{VideoAdjustmentProperty, VideoAdjustments};

#[path = "enhance/clip_inspector.rs"]
mod clip_inspector;
#[path = "enhance/filter_presets.rs"]
mod preset_catalog;
#[cfg(test)]
#[path="enhance/filter_panel_tests.rs"]
mod filter_panel_tests;
pub(super) use clip_inspector::{ClipEnhanceActions,ClipEnhanceHost,use_clip_enhance};

#[derive(Clone,PartialEq)]
pub(super) struct ScopedAdjustmentDraft {pub scope:kelios_project::VideoFilterScope,pub settings:VideoAdjustments}
#[derive(Clone,Copy)]
pub(super) struct ScopedAdjustmentPreview {pub draft:Signal<Option<ScopedAdjustmentDraft>>}
fn preview_settings(scope:&kelios_project::VideoFilterScope,settings:VideoAdjustments,mut track:Signal<Option<VideoAdjustments>>,mut clip:Signal<Option<ScopedAdjustmentDraft>>) {
    if matches!(scope,kelios_project::VideoFilterScope::Track {..}) {track.set(Some(settings));}
    else {clip.set(Some(ScopedAdjustmentDraft {scope:scope.clone(),settings}));}
}

fn clear_preview(scope:Option<&kelios_project::VideoFilterScope>,mut track:Signal<Option<VideoAdjustments>>,mut clip:Signal<Option<ScopedAdjustmentDraft>>) {
    match scope {
        Some(kelios_project::VideoFilterScope::Track {..})=>{if track.peek().is_some(){track.set(None);}},
        Some(scope) if clip.peek().as_ref().is_some_and(|draft| &draft.scope==scope)=>clip.set(None),
        _=>{}
    }
}

pub(super) fn enhance_scope(project:&ProjectManifest,clip_id:Option<&str>)->Option<kelios_project::VideoFilterScope> {
    let track=project.tracks.iter().find(|track|track.kind==TrackKind::Screen)?;
    let scope=match clip_id {
        Some(clip_id)=>kelios_project::VideoFilterScope::Clip {track_id:track.id.clone(),clip_id:clip_id.into()},
        None=>kelios_project::VideoFilterScope::Track {track_id:track.id.clone()},
    };
    project.scoped_video_adjustments(&scope).ok().map(|_|scope)
}
pub(super) fn adjustment_config(settings:VideoAdjustments)->serde_json::Value {
    serde_json::json!({"enabled":!settings.neutral(),"lut":settings.lut(),"sharpness":f64::from(settings.sharpness)/200.0,
        "grain":f64::from(settings.grain)/100.0*0.20,"vignette":f64::from(settings.vignette)/100.0*0.85})
}

fn filter_presets()-> &'static [preset_catalog::FilterPreset] {preset_catalog::presets()}
fn adjustment_group(property:VideoAdjustmentProperty)->&'static str {
    use VideoAdjustmentProperty::*;
    match property {Warmth|Tint=>"White Balance",Exposure|Brightness|Contrast|Highlights|Shadows=>"Tone",_=>"Creative"}
}

#[component]
pub(super) fn FilterPanel(session:Signal<Option<EditorSessionInfo>>,#[props(default)] clip_id:Option<String>,busy:Signal<bool>,error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>)->Element {
    let mut categories=Vec::new();
    for preset in filter_presets() {if !categories.contains(&preset.category.as_str()) {categories.push(preset.category.as_str());}}
    let scope=session.read().as_ref().and_then(|active|enhance_scope(&active.project,clip_id.as_deref()));
    let sample_namespace=clip_id.as_deref().map_or_else(||"track".to_string(),|id|format!("clip-{id}"));
    let saved=session.read().as_ref().and_then(|active|scope.as_ref().and_then(|scope|active.project.scoped_video_adjustments(scope).ok()));
    let thumbnail=session.read().as_ref().and_then(|active| {
        let track=active.project.tracks.iter().find(|track|track.kind==TrackKind::Screen)?;
        let clip=match clip_id.as_deref() {Some(id)=>track.clips.iter().find(|clip|clip.id==id),None=>track.clips.first()}?;
        active.asset_paths.iter().find(|path|path.asset_id==clip.asset_id)?.thumbnail_path.as_ref().map(|path|convert_file_src(path))
    });
    use_filter_gallery(sample_namespace.clone(),thumbnail);
    rsx! {section {class:"editor-filter-panel","data-filter-loading":"progressive-skeletons",
        if scope.is_none(){p {class:"editor-panel-hint","No main video target is available."}}
        if saved.is_some_and(|settings|!filter_presets().iter().any(|preset|preset.settings==settings)){p {class:"editor-panel-hint","Current look: Custom · adjusted in Enhance"}}
        for category in categories {
        section {key:"{category}",class:"editor-filter-category",aria_label:"{category}",
            h3 {"{category}"}
            div {class:"editor-filter-grid",
            for preset in filter_presets().iter().filter(|preset|preset.category==category) {
                {let settings=preset.settings;rsx! {
                button {key:"{preset.id}",r#type:"button",class:if saved==Some(settings){"editor-filter-card selected"}else{"editor-filter-card"},
                    aria_pressed:saved==Some(settings),aria_busy:"true",disabled:busy()||scope.is_none(),title:format!("{} — {}{}",preset.name,preset.description,if preset.best_for.is_empty(){String::new()}else{format!(" · Best for: {}",preset.best_for)}),
                    onclick:{let scope=scope.clone();move |_|{if let Some(scope)=scope.clone(){submit_editor_edit(EditOperation::SetScopedVideoAdjustments {scope,settings},session,busy,error,can_undo,can_redo);}}},
                    div {class:"editor-filter-sample-frame",
                        canvas {id:format!("editor-filter-sample-{sample_namespace}-{}",preset.id),width:"192",height:"108","data-sample-state":"loading",aria_hidden:"true"}
                        span {class:"editor-filter-skeleton",aria_hidden:"true"}
                    }
                    span {"{preset.name}"}
                    if saved==Some(settings){Check {class:"editor-filter-check",size:14}}
                }}}
            }
            }
        }
        }
    }}
}

fn use_filter_gallery(namespace:String,source:Option<String>) {
    let mut evaluator=use_signal(||None::<document::Eval>);
    let mut registered_namespace=use_signal(||None::<String>);
    // Only cheap descriptors at mount. Color tables are requested by visible
    // cards after first paint, never synchronously built for all 70 presets.
    let catalog=use_hook(||filter_presets().iter().map(filter_sample_descriptor).collect::<Vec<_>>());
    use_effect(use_reactive!(|(namespace,source)|{
        let current=evaluator().unwrap_or_else(||{
            let current=document::eval(&format!("{}\n{}",include_str!("../../../../assets/thumbnail-colors.js"),include_str!("../../../../assets/filter-samples.js")));
            evaluator.set(Some(current));current
        });
        if registered_namespace.peek().as_ref()!=Some(&namespace) {
            let definitions=filter_presets().iter().zip(&catalog).map(|(preset,config)|{
                let mut config=config.clone();config["id"]=format!("editor-filter-sample-{namespace}-{}",preset.id).into();config
            }).collect::<Vec<_>>();
            let _=current.send(serde_json::json!({"catalog":definitions}));
            registered_namespace.set(Some(namespace.clone()));
        }
        let cards=filter_presets().iter()
            .map(|preset|format!("editor-filter-sample-{namespace}-{}",preset.id)).collect::<Vec<_>>();
        let _=current.send(serde_json::json!({"source":source,"cards":cards}));
    }));
    use_future(move ||async move {
        loop {
            let Some(mut current)=evaluator() else {next_animation_frame().await;continue;};
            while let Ok(request)=current.recv::<FilterSampleRequest>().await {
                // Two frame boundaries allow the panel/skeletons to paint
                // before synchronous Rust LUT math runs for this one card.
                next_animation_frame().await;next_animation_frame().await;
                let config=filter_presets().iter().find(|p|p.id==request.preset_id)
                    .map(|preset|adjustment_config(preset.settings));
                if current.send(serde_json::json!({"prepared":request.prepare,"config":config})).is_err() {break;}
            }
            break;
        }
    });
    use_drop(move ||{if let Some(current)=evaluator(){let _=current.send(serde_json::json!({"stop":true}));}});
}

#[derive(serde::Deserialize)]
struct FilterSampleRequest {prepare:String,preset_id:String}

fn filter_sample_descriptor(preset:&preset_catalog::FilterPreset)->serde_json::Value {
    serde_json::json!({"preset_id":preset.id,"enabled":!preset.settings.neutral(),"cache_key":preset.settings})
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
    #[props(default)] clip_id:Option<String>,
) -> Element {
    let mut dragging = use_signal(|| false);
    let local_clip_draft=use_signal(||None::<ScopedAdjustmentDraft>);
    let clip_draft=try_consume_context::<ScopedAdjustmentPreview>().map_or(local_clip_draft,|context|context.draft);
    let scope={let active=session.read();active.as_ref().and_then(|active| {
        enhance_scope(&active.project,clip_id.as_deref())
    })};
    let mut previous_scope=use_signal(||None::<kelios_project::VideoFilterScope>);
    let observed_scope=scope.clone();
    use_effect(use_reactive!(|(observed_scope,)|{
        if *previous_scope.peek()!=observed_scope {
            let previous=previous_scope.peek().clone();clear_preview(previous.as_ref(),draft,clip_draft);
            dragging.set(false);previous_scope.set(observed_scope);
        }
    }));
    use_drop(move || {let scope=previous_scope.peek().clone();clear_preview(scope.as_ref(),draft,clip_draft);});
    let clearing_scope=scope.clone();
    use_effect(use_reactive!(|(clearing_scope,)| {
        if !dragging() && editor_commands::editor_idle_revision().is_some() {
            clear_preview(clearing_scope.as_ref(),draft,clip_draft);
        }
    }));
    let saved = session
        .read()
        .as_ref()
        .and_then(|active| scope.as_ref().and_then(|scope|active.project.scoped_video_adjustments(scope).ok()))
        .unwrap_or_default();
    let settings = if clip_id.is_none() {draft().unwrap_or(saved)}else{clip_draft().filter(|draft|Some(&draft.scope)==scope.as_ref()).map_or(saved,|draft|draft.settings)};
    rsx! {
        div { class: "editor-video-adjustments",
            div {class:"context-help-heading",p {class:"editor-panel-hint",if clip_id.is_none() {"Entire main video track"}else{"Selected clip only"}}
            InfoHint {label:"Enhance scope",text:if clip_id.is_none() {
                "To enhance a single clip, right-click it and choose Enhance to open floating controls."
            } else {"Whole-track adjustments still apply afterward."}}}
            if scope.is_none(){p {class:"editor-panel-hint",role:"status","No main video is available to enhance."}}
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
    fn sidebar_always_targets_the_track_and_floating_controls_target_only_the_requested_clip() {
        use kelios_project::VideoFilterScope;
        let mut project=ProjectManifest::new("enhance-scope",4.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        assert_eq!(enhance_scope(&project,None),Some(VideoFilterScope::Track {track_id:"track-screen".into()}));
        assert_eq!(enhance_scope(&project,Some("clip-screen")),Some(VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()}));
        assert!(enhance_scope(&project,Some("missing")).is_none());
        assert!(enhance_scope(&ProjectManifest::new("empty",1.0,30),None).is_none());
    }

    fn preview_fixture()->Element {
        let state=consume_context::<std::rc::Rc<std::cell::RefCell<Option<(Signal<Option<VideoAdjustments>>,Signal<Option<ScopedAdjustmentDraft>>)>>>>();
        let track=use_signal(||None);
        let clip=use_signal(||None);
        *state.borrow_mut()=Some((track,clip));
        rsx! {}
    }

    #[test]
    fn closing_one_enhance_surface_does_not_clear_the_other_scopes_preview() {
        use kelios_project::VideoFilterScope;
        let state=std::rc::Rc::new(std::cell::RefCell::new(None::<(Signal<Option<VideoAdjustments>>,Signal<Option<ScopedAdjustmentDraft>>)>));
        let mut dom=dioxus::dioxus_core::VirtualDom::new(preview_fixture);
        dom.provide_root_context(state.clone());dom.rebuild_to_vec();
        let (track,clip)=state.borrow().unwrap();
        dom.runtime().in_scope(track.origin_scope(),||{
            let track_scope=VideoFilterScope::Track {track_id:"track-screen".into()};
            let clip_scope=VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()};
            let track_settings=VideoAdjustments {contrast:20,..Default::default()};
            let clip_settings=VideoAdjustments {warmth:30,..Default::default()};
            preview_settings(&track_scope,track_settings,track,clip);
            preview_settings(&clip_scope,clip_settings,track,clip);
            assert_eq!(*track.peek(),Some(track_settings));
            assert_eq!(clip.peek().as_ref().unwrap().settings,clip_settings);
            clear_preview(Some(&track_scope),track,clip);
            assert!(track.peek().is_none());assert!(clip.peek().is_some());
            preview_settings(&track_scope,track_settings,track,clip);
            clear_preview(Some(&clip_scope),track,clip);
            assert!(clip.peek().is_none());assert_eq!(*track.peek(),Some(track_settings));
        });
    }

    #[test]
    fn presets_are_distinct_valid_color_only_and_groups_cover_all_controls() {
        let presets=filter_presets();
        assert!(presets[0].settings.neutral());
        for (index,preset) in presets.iter().take(6).enumerate(){
            let settings=preset.settings;
            assert!(settings.valid());
            assert_eq!((settings.sharpness,settings.grain,settings.vignette),(0,0,0));
            assert!(!presets[..index].iter().any(|other|other.settings==settings));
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
        rsx! {VideoAdjustmentPanel {session,draft,busy,error,can_undo,can_redo}}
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
