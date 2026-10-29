use super::*;
use kelios_project::{CanvasAmbient,CanvasBackgroundMode};
#[path = "canvas_pattern.rs"]
mod pattern;
pub(super) use pattern::PatternPreview;

fn background_controls_visible(canvas:kelios_project::OutputCanvas,padding:u8)->bool {
    canvas.aspect!=kelios_project::OutputAspect::Portrait
        || canvas.framing.fit!=kelios_project::CanvasFit::Fill || padding>0
}

#[component]
pub(super) fn CanvasBackgroundControls(
    settings:CanvasAmbient,session:Signal<Option<EditorSessionInfo>>,busy:Signal<bool>,
    error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,
    color_controls:Element,
    padding_percent:u8,
    on_padding_input:EventHandler<f64>,
    on_padding_commit:EventHandler<f64>,
) -> Element {
    // Drafts reconcile on commit acknowledgement, not on intermediate replies.
    let mut draft=use_signal(||None::<CanvasAmbient>);
    let mut dragging=use_signal(||false);
    use_effect(use_reactive!(|(settings)|{
        let _=error();
        if !dragging()&&!editor_commands::editor_edits_pending(){draft.set(None);preview_ambient(settings,false);}
    }));
    let mut shown=draft().unwrap_or(settings);
    if shown.mode==CanvasBackgroundMode::VideoFill {shown.mode=CanvasBackgroundMode::BlurredVideo;}
    let background_visible=session.read().as_ref().is_none_or(|active|background_controls_visible(active.project.output_canvas,padding_percent));
    rsx! {div {class:"canvas-background-controls",
        if background_visible {
        span {"Background"}
        div {class:"canvas-background-modes",role:"group",aria_label:"Canvas background type",
            for (mode,label) in [(CanvasBackgroundMode::Color,"Color"),(CanvasBackgroundMode::BlurredVideo,"Glass Video"),(CanvasBackgroundMode::ImagePattern,"Image Pattern")] {
                button {r#type:"button",disabled:busy(),aria_pressed:shown.mode==mode,
                    class:if shown.mode==mode {"selected"}else{""},
                    onclick:move |_| {
                        if mode==CanvasBackgroundMode::ImagePattern && session.peek().as_ref().is_none_or(|active|active.project.canvas_pattern.is_none()) {
                            pattern::open_pattern_import(session,busy,error,can_undo,can_redo);
                            return;
                        }
                        let next=CanvasAmbient {mode,..draft().unwrap_or(settings)};
                        draft.set(Some(next));
                        submit_editor_edit(EditOperation::SetCanvasAmbient {settings:next},session,busy,error,can_undo,can_redo);
                    },"{label}"
                }
            }
        }
        }
        div {class:"canvas-background-viewport",
        div {class:match shown.mode {CanvasBackgroundMode::Color=>"canvas-background-pages",CanvasBackgroundMode::ImagePattern=>"canvas-background-pages show-pattern",_=>"canvas-background-pages show-video"},
        div {class:"canvas-background-page canvas-color-slot",
            inert:(shown.mode!=CanvasBackgroundMode::Color).then_some(""),aria_hidden:shown.mode!=CanvasBackgroundMode::Color,
            if background_visible { {color_controls.clone()} }
            CanvasPaddingControl {value:padding_percent,disabled:busy(),oninput:on_padding_input,oncommit:on_padding_commit}
        }
        div {class:"canvas-background-page canvas-ambient-options",
            inert:(shown.mode!=CanvasBackgroundMode::BlurredVideo).then_some(""),aria_hidden:shown.mode!=CanvasBackgroundMode::BlurredVideo,
            div {class:"canvas-ambient-options-inner",
            if background_visible {
            InfoHeading {label:"Glass background",text:"A frosted-glass backdrop with soft diffusion and a subtle sheen. Your video stays sharp."}
            for (blur,label,value) in [(true,"Glass strength",shown.blur_percent),(false,"Background dimming",shown.dim_percent)] {
                    label {class:"editor-canvas-setting",span {"{label}: {value}%"}
                        SettingsSlider {class:"canvas-ambient-slider",aria_label:label,value:f64::from(value),min:0.0,max:100.0,step:1.0,disabled:busy(),
                            oninput:move |value:f64| {
                                dragging.set(true);let mut next=draft().unwrap_or(settings);
                                if blur {next.blur_percent=value.round() as u8;}else{next.dim_percent=value.round() as u8;}
                                draft.set(Some(next));
                                preview_ambient(next,true);
                            },
                            oncommit:move |value:f64| {
                                dragging.set(false);let mut next=draft().unwrap_or(settings);
                                if blur {next.blur_percent=value.round() as u8;}else{next.dim_percent=value.round() as u8;}
                                draft.set(Some(next));
                                submit_editor_edit(EditOperation::SetCanvasAmbient {settings:next},session,busy,error,can_undo,can_redo);
                            }
                        }
                    }
            }
            }
            CanvasPaddingControl {value:padding_percent,disabled:busy(),oninput:on_padding_input,oncommit:on_padding_commit}
            }
        }
        div {class:"canvas-background-page canvas-pattern-options",
            inert:(shown.mode!=CanvasBackgroundMode::ImagePattern).then_some(""),aria_hidden:shown.mode!=CanvasBackgroundMode::ImagePattern,
            if background_visible {
                pattern::PatternControls {session,busy,error,can_undo,can_redo}
                {color_controls}
            }
            CanvasPaddingControl {value:padding_percent,disabled:busy(),oninput:on_padding_input,oncommit:on_padding_commit}
        }
        }
        }
    }}
}

#[component]
fn CanvasPaddingControl(value:u8,disabled:bool,oninput:EventHandler<f64>,oncommit:EventHandler<f64>)->Element {
    rsx! {label {class:"editor-canvas-setting", "data-canvas-padding-control":value.to_string(),
        span {"Padding: {value}%"}
        SettingsSlider {class:"canvas-padding-slider",aria_label:"Canvas padding",disabled,
            value:f64::from(value),min:0.0,max:20.0,step:1.0,oninput,oncommit}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell,rc::Rc};
    use dioxus::dioxus_core::{AttributeValue,Mutation,Mutations,VirtualDom};

    #[derive(Default)]
    struct PanelSignals {
        padding:Option<Signal<u8>>,
        session:Option<Signal<Option<EditorSessionInfo>>>,
    }

    fn pattern_panel_fixture()->Element {
        let canvas=try_consume_context::<kelios_project::OutputCanvas>();
        let padding=use_signal(||canvas.map_or(8,|canvas|canvas.padding_percent));
        let session=use_signal(|| {
            let mut project=ProjectManifest::new("pattern-panel",2.0,30);
            project.assets.push(kelios_project::ProjectAsset {id:"logo".into(),kind:kelios_project::AssetKind::Image,
                display_name:Some("logo.png".into()),is_element:true,generated:false,relative_path:"logo.png".into(),duration_ticks:5_000_000,waveform:None});
            project.apply_edit(EditOperation::SetCanvasPattern {settings:Some(kelios_project::CanvasPattern::new("logo".into()))}).unwrap();
            if let Some(canvas)=canvas {project.output_canvas=canvas;}
            Some(EditorSessionInfo {edit_revision:None,output_path:"fixture".into(),project,asset_paths:vec![],source_aspect_ratio:None,recovery_notice:None})
        });
        if let Some(state)=try_consume_context::<Rc<RefCell<PanelSignals>>>() {
            *state.borrow_mut()=PanelSignals {padding:Some(padding),session:Some(session)};
        }
        let busy=use_signal(||false);let error=use_signal(String::new);
        let can_undo=use_signal(||false);let can_redo=use_signal(||false);
        let settings=session.read().as_ref().unwrap().project.output_canvas.ambient;
        rsx! {CanvasBackgroundControls {settings,session,busy,error,can_undo,can_redo,
            padding_percent:padding(),on_padding_input:move |_|{},on_padding_commit:move |_|{},
            color_controls:rsx! {color_wheel::ColorWheel {value:0,disabled:false,saving:false,oncommit:move |_|{}}}
        }}
    }

    #[test]
    fn three_canvas_pages_keep_padding_and_independent_color_picker_ids() {
        let mut dom=VirtualDom::new(pattern_panel_fixture);
        let mutations=dom.rebuild_to_vec();
        let ids=mutations.edits.iter().filter_map(|edit|match edit {
            Mutation::SetAttribute {name:"id",value:AttributeValue::Text(value),..} if value.starts_with("canvas-color-wheel-")=>Some(value.clone()),
            _=>None,
        }).collect::<Vec<_>>();
        assert_eq!(ids.len(),2,"Color and pattern each mount their own picker");
        assert_ne!(ids[0],ids[1],"A repeated picker must not share DOM ownership");
        assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,
            Mutation::SetAttribute {name:"data-canvas-padding-control",value:AttributeValue::Text(value),..} if value=="8")).count(),3);
    }

    fn shared_padding_fixture()->Element {
        let state=consume_context::<Rc<RefCell<Option<Signal<u8>>>>>();
        let padding=use_signal(||8u8);*state.borrow_mut()=Some(padding);
        rsx! {div {
            CanvasPaddingControl {value:padding(),disabled:false,oninput:move |_|{},oncommit:move |_|{}}
            CanvasPaddingControl {value:padding(),disabled:false,oninput:move |_|{},oncommit:move |_|{}}
        }}
    }

    #[test]
    fn both_sliding_pages_receive_the_same_live_padding_value() {
        let state=Rc::new(RefCell::new(None::<Signal<u8>>));
        let mut dom=VirtualDom::new(shared_padding_fixture);dom.provide_root_context(state.clone());
        let mut mutations=Mutations::default();dom.rebuild(&mut mutations);
        let values=|mutations:&Mutations|mutations.edits.iter().filter_map(|edit|match edit {
            Mutation::SetAttribute {name:"data-canvas-padding-control",value:AttributeValue::Text(value),..}=>Some(value.clone()),
            _=>None,
        }).collect::<Vec<_>>();
        assert_eq!(values(&mutations),vec!["8","8"]);
        let mut padding=state.borrow().unwrap();dom.in_runtime(||padding.set(12));
        dom.process_events();mutations=Mutations::default();dom.render_immediate(&mut mutations);
        assert_eq!(values(&mutations),vec!["12","12"]);
    }

    #[test]
    fn background_visibility_only_hides_unpadded_portrait_fill() {
        use kelios_project::{CanvasFit,OutputAspect,OutputCanvas};
        for aspect in [OutputAspect::Source,OutputAspect::Wide,OutputAspect::Square,OutputAspect::Portrait] {
            for fit in [CanvasFit::Fit,CanvasFit::Fill] {
                for padding in [0,1,20] {
                    let mut canvas=OutputCanvas {aspect,..Default::default()};canvas.framing.fit=fit;
                    assert_eq!(background_controls_visible(canvas,padding),
                        aspect!=OutputAspect::Portrait||fit!=CanvasFit::Fill||padding>0);
                }
            }
        }
    }

    #[test]
    fn zero_padding_hides_all_background_modes_but_keeps_slider_and_saved_settings() {
        use kelios_project::{CanvasFit,OutputAspect,OutputCanvas};
        for mode in [CanvasBackgroundMode::Color,CanvasBackgroundMode::BlurredVideo,CanvasBackgroundMode::ImagePattern] {
            let mut canvas=OutputCanvas {aspect:OutputAspect::Portrait,padding_percent:8,background_rgb:0x123456,..Default::default()};
            canvas.framing.fit=CanvasFit::Fill;canvas.ambient.mode=mode;
            let state=Rc::new(RefCell::new(PanelSignals::default()));
            let mut dom=VirtualDom::new(pattern_panel_fixture);
            dom.provide_root_context(canvas);dom.provide_root_context(state.clone());
            let initial=dom.rebuild_to_vec();
            let padding_ids=|mutations:&Mutations|{let mut ids=mutations.edits.iter().filter_map(|edit|match edit {
                Mutation::SetAttribute {name:"data-canvas-padding-control",id,..}=>Some(*id),_=>None,
            }).collect::<Vec<_>>();ids.sort_by_key(|id|id.0);ids};
            let ids=padding_ids(&initial);assert_eq!(ids.len(),3);
            let session=state.borrow().session.unwrap();
            let original=dom.in_runtime(||session.peek().as_ref().unwrap().project.clone());
            let mut padding=state.borrow().padding.unwrap();
            dom.in_runtime(||padding.set(0));dom.process_events();
            let mut hidden=Mutations::default();dom.render_immediate(&mut hidden);
            assert_eq!(padding_ids(&hidden),ids,"Crossing zero must not replace a captured slider");
            let mut at_zero=VirtualDom::new(pattern_panel_fixture);
            at_zero.provide_root_context(OutputCanvas {padding_percent:0,..canvas});
            let zero=at_zero.rebuild_to_vec();
            assert_eq!(padding_ids(&zero).len(),3,"The selected page must still contain Padding");
            assert!(!zero.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"id",value:AttributeValue::Text(value),..} if value.starts_with("canvas-color-wheel-"))),"No hidden background pickers should mount");
            assert!(!zero.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"aria-pressed",..})),"Background mode controls should not mount");
            dom.in_runtime(||padding.set(1));dom.process_events();
            let mut restored=Mutations::default();dom.render_immediate(&mut restored);
            assert_eq!(padding_ids(&restored),ids);
            assert!(restored.edits.iter().any(|edit|matches!(edit,
                Mutation::SetAttribute {name:"aria-pressed",..})),"Background controls return with positive padding");
            dom.in_runtime(||assert_eq!(session.peek().as_ref().unwrap().project,original,"Visibility must not mutate saved settings or pattern assets"));
        }
    }
}

fn preview_ambient(settings:CanvasAmbient,draft:bool) {
    let _=document::eval(&format!("document.getElementById('editor-preview-ambient')?.keliosAmbientUpdate?.({},{});",serde_json::to_string(&settings).unwrap(),draft));
}

#[component]
pub(super) fn AmbientPreview(settings:CanvasAmbient,mut error:Signal<String>) -> Element {
    let mut evaluator=use_signal(||None::<document::Eval>);
    use_effect(use_reactive!(|(settings)|{
        let current=evaluator().unwrap_or_else(|| {
            let mut current=document::eval(include_str!("../../../../assets/canvas-ambient.js"));
            spawn(async move {while let Ok(message)=current.recv::<String>().await {error.set(message);}});
            evaluator.set(Some(current));current
        });
        let _=current.send(serde_json::json!({"settings":settings,"pending":editor_commands::editor_edits_pending()}));
    }));
    use_drop(move||{if let Some(current)=evaluator(){let _=current.send(serde_json::json!({"stop":true}));}});
    rsx! {canvas {id:"editor-preview-ambient",class:"editor-preview-ambient",aria_hidden:true}}
}
