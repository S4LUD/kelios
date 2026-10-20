use super::*;
use kelios_project::{CanvasFit,CanvasFraming};

fn preview(settings:CanvasFraming) {
    let Some(document)=web_sys::window().and_then(|window|window.document()) else {return;};
    let Some(canvas)=document.get_element_by_id("editor-preview-canvas") else {return;};
    // A Standard control unmount must not overwrite the new Reels renderer.
    if canvas.get_attribute("data-reels-layout").is_some_and(|value|value!="standard") {return;}
    let _=canvas.set_attribute("data-canvas-fit",if settings.fit==CanvasFit::Fill {"fill"}else{"fit"});
    let _=canvas.set_attribute("data-canvas-position-x",&settings.x_percent.to_string());
    let _=canvas.set_attribute("data-canvas-position-y",&settings.y_percent.to_string());
    // Reject even a late native-surface acknowledgement while drafting Fill.
    // Restore the exact guard on rollback too, without touching playback time.
    let web=settings.fit==CanvasFit::Fill || canvas.get_attribute("data-canvas-background").as_deref()==Some("video");
    let _=canvas.set_attribute("data-canvas-ambient",if web {"video"}else{"color"});
    if let Some(viewport)=document.get_element_by_id("editor-preview-viewport") {
        let _=viewport.set_attribute("data-canvas-ambient",if web {"video"}else{"color"});
    }
    if web {
        if let Some(root)=document.document_element() {
            let classes=root.class_name().split_whitespace().filter(|name|*name!="native-editor-active").collect::<Vec<_>>().join(" ");
            root.set_class_name(&classes);
        }
    }
    position_editor_camera_overlay();
}

#[component]
pub(super) fn CanvasFramingControls(
    settings:CanvasFraming,session:Signal<Option<EditorSessionInfo>>,busy:Signal<bool>,
    error:Signal<String>,can_undo:Signal<bool>,can_redo:Signal<bool>,
) -> Element {
    let mut draft=use_signal(||None::<CanvasFraming>);
    let mut dragging=use_signal(||false);
    use_effect(use_reactive!(|(settings)| {
        let _=error();
        if !dragging()&&!editor_commands::editor_edits_pending() {
            draft.set(None);preview(settings);
        }
    }));
    use_drop(move || {
        if let Some(active)=session.peek().as_ref() {preview(active.project.output_canvas.framing);}
    });
    let shown=draft().unwrap_or(settings);
    let following=session.read().as_ref().is_some_and(|active|active.project.canvas_follow_active());
    rsx! {div {class:"canvas-framing-controls",
        span {"Video framing"}
        div {class:"canvas-framing-modes",role:"group",aria_label:"Video framing",
            for (fit,label) in [(CanvasFit::Fit,"Fit"),(CanvasFit::Fill,"Fill")] {
                button {r#type:"button",disabled:busy(),class:if shown.fit==fit {"selected"}else{""},aria_pressed:shown.fit==fit,
                    onclick:move |_| {
                        let next=CanvasFraming {fit,..draft().unwrap_or(settings)};
                        draft.set(Some(next));preview(next);
                        submit_editor_edit(EditOperation::SetCanvasFraming {settings:next},session,busy,error,can_undo,can_redo);
                    },"{label}"
                }
            }
        }
        if shown.fit==CanvasFit::Fill {
            p {class:"editor-panel-hint",if following {"Follow Activity controls framing. Turn it off below to adjust the saved manual position."}else{"Fills the canvas without stretching. Position the part of the video you want to keep visible."}}
            for (horizontal,label,value) in [(true,"Horizontal position",shown.x_percent),(false,"Vertical position",shown.y_percent)] {
                label {class:"editor-canvas-setting",span {"{label}: {value}%"}
                    SettingsSlider {class:"canvas-framing-slider",aria_label:label,value:f64::from(value),min:0.0,max:100.0,step:1.0,disabled:busy()||following,
                        oninput:move |value:f64| {
                            dragging.set(true);let mut next=draft().unwrap_or(settings);
                            if horizontal {next.x_percent=value.round() as u8;}else{next.y_percent=value.round() as u8;}
                            draft.set(Some(next));preview(next);
                        },
                        oncommit:move |value:f64| {
                            dragging.set(false);let mut next=draft().unwrap_or(settings);
                            if horizontal {next.x_percent=value.round() as u8;}else{next.y_percent=value.round() as u8;}
                            draft.set(Some(next));preview(next);
                            submit_editor_edit(EditOperation::SetCanvasFraming {settings:next},session,busy,error,can_undo,can_redo);
                        }
                    }
                }
            }
            button {r#type:"button",class:"canvas-framing-center",disabled:busy()||following||shown.x_percent==50&&shown.y_percent==50,
                onclick:move |_| {
                    let next=CanvasFraming {x_percent:50,y_percent:50,..draft().unwrap_or(settings)};
                    draft.set(Some(next));preview(next);
                    submit_editor_edit(EditOperation::SetCanvasFraming {settings:next},session,busy,error,can_undo,can_redo);
                },"Center video"
            }
        } else {
            p {class:"editor-panel-hint","Shows the entire video. Empty space uses your chosen background."}
        }
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    use dioxus::dioxus_core::{AttributeValue,Mutation,VirtualDom};

    fn fixture(fit:CanvasFit)->Element {
        let session=use_signal(||None::<EditorSessionInfo>);let busy=use_signal(||false);
        let error=use_signal(String::new);let can_undo=use_signal(||false);let can_redo=use_signal(||false);
        rsx! {CanvasFramingControls {settings:CanvasFraming {fit,..Default::default()},session,busy,error,can_undo,can_redo}}
    }
    fn fit_fixture()->Element {fixture(CanvasFit::Fit)}
    fn fill_fixture()->Element {fixture(CanvasFit::Fill)}

    #[test]
    fn positioning_controls_only_appear_in_fill_and_use_standard_sliders() {
        for (fixture,count) in [(fit_fixture as fn()->Element,0),(fill_fixture as fn()->Element,2)] {
            let mut dom=VirtualDom::new(fixture);
            let mutations=dom.rebuild_to_vec();
            assert_eq!(mutations.edits.iter().filter(|edit|matches!(edit,
                Mutation::SetAttribute {name:"class",value:AttributeValue::Text(value),..} if value.contains("canvas-framing-slider"))).count(),count);
        }
    }
}
