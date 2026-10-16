use super::*;
use kelios_project::{CanvasAmbient,CanvasBackgroundMode};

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
    rsx! {div {class:"canvas-background-controls",
        div {class:"canvas-background-modes",role:"group",aria_label:"Canvas background type",
            for (mode,label) in [(CanvasBackgroundMode::Color,"Color"),(CanvasBackgroundMode::BlurredVideo,"Glass Video")] {
                button {r#type:"button",disabled:busy(),aria_pressed:shown.mode==mode,
                    class:if shown.mode==mode {"selected"}else{""},
                    onclick:move |_| {
                        let next=CanvasAmbient {mode,..draft().unwrap_or(settings)};
                        draft.set(Some(next));
                        submit_editor_edit(EditOperation::SetCanvasAmbient {settings:next},session,busy,error,can_undo,can_redo);
                    },"{label}"
                }
            }
        }
        div {class:"canvas-background-viewport",
        div {class:if shown.mode==CanvasBackgroundMode::Color {"canvas-background-pages"}else{"canvas-background-pages show-video"},
        div {class:"canvas-background-page canvas-color-slot",
            inert:(shown.mode!=CanvasBackgroundMode::Color).then_some(""),aria_hidden:shown.mode!=CanvasBackgroundMode::Color,
            {color_controls}
            CanvasPaddingControl {value:padding_percent,disabled:busy(),oninput:on_padding_input,oncommit:on_padding_commit}
        }
        div {class:"canvas-background-page canvas-ambient-options",
            inert:(shown.mode==CanvasBackgroundMode::Color).then_some(""),aria_hidden:shown.mode==CanvasBackgroundMode::Color,
            div {class:"canvas-ambient-options-inner",
            p {class:"editor-panel-hint","A frosted-glass backdrop with soft diffusion and a subtle sheen. Your video stays sharp."}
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
            CanvasPaddingControl {value:padding_percent,disabled:busy(),oninput:on_padding_input,oncommit:on_padding_commit}
            }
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
