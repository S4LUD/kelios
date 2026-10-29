use super::*;
use kelios_project::CanvasPattern;

pub(super) fn open_pattern_import(
    session: Signal<Option<EditorSessionInfo>>, busy: Signal<bool>, error: Signal<String>,
    can_undo: Signal<bool>, can_redo: Signal<bool>,
) {
    submit_editor_asset_import("canvas_pattern", session, busy, error, can_undo, can_redo);
}

#[component]
pub(super) fn PatternControls(
    session: Signal<Option<EditorSessionInfo>>, busy: Signal<bool>, error: Signal<String>,
    can_undo: Signal<bool>, can_redo: Signal<bool>,
) -> Element {
    let settings = session.read().as_ref().and_then(|active|active.project.canvas_pattern.clone());
    let source = session.read().as_ref().and_then(|active| {
        let pattern = active.project.canvas_pattern.as_ref()?;
        active.asset_paths.iter().find(|path|path.asset_id==pattern.asset_id).map(|path|editor_asset_source(&path.path))
    });
    let mut draft = use_signal(||None::<CanvasPattern>);
    let mut dragging = use_signal(||false);
    use_effect(use_reactive!(|(settings)| {
        let _ = settings;
        let _ = error();
        if !dragging() && !editor_commands::editor_edits_pending() { draft.set(None); }
    }));
    let shown = draft().or(settings);
    rsx! { div {class:"canvas-pattern-controls",
        InfoHeading {label:"Pattern logo",text:"Square logos work best; 512 × 512 recommended. Transparent PNG or WebP reveals the color below."}
        div {class:"canvas-pattern-actions",
            if let Some(source)=source { img {class:"canvas-pattern-image",src:source,alt:"Current repeating logo"} }
            button {r#type:"button",class:"app-primary-action",disabled:busy(),onclick:move |_|open_pattern_import(session,busy,error,can_undo,can_redo),
                if shown.is_some() {"Replace image"}else{"Upload image"}
            }
            if shown.is_some() {
                button {r#type:"button",class:"canvas-pattern-remove",disabled:busy(),onclick:move |_|submit_editor_edit(
                    EditOperation::SetCanvasPattern {settings:None},session,busy,error,can_undo,can_redo),"Remove"}
            }
        }
        if let Some(settings)=shown {
            for (size,label,value,max) in [(true,"Logo size",settings.size_percent,30.0),(false,"Spacing",settings.spacing_percent,100.0)] {
                {
                    let input_settings=settings.clone();
                    let commit_settings=settings.clone();
                    rsx! {label {class:"editor-canvas-setting",span {"{label}: {value}%"}
                        SettingsSlider {class:"canvas-pattern-slider",aria_label:label,value:f64::from(value),min:if size {5.0}else{0.0},max,step:1.0,disabled:busy(),
                            oninput:move |value:f64| {
                                dragging.set(true);
                                let mut next=draft().unwrap_or_else(||input_settings.clone());
                                if size {next.size_percent=value.round() as u8;}else{next.spacing_percent=value.round() as u8;}
                                let json=serde_json::to_string(&next).unwrap();
                                let _=document::eval(&format!("document.getElementById('editor-preview-pattern')?.keliosPatternUpdate?.({json});"));
                                draft.set(Some(next));
                            },
                            oncommit:move |value:f64| {
                                dragging.set(false);
                                let mut next=draft().unwrap_or_else(||commit_settings.clone());
                                if size {next.size_percent=value.round() as u8;}else{next.spacing_percent=value.round() as u8;}
                                draft.set(Some(next.clone()));
                                submit_editor_edit(EditOperation::SetCanvasPattern {settings:Some(next)},session,busy,error,can_undo,can_redo);
                            }
                        }
                    }}
                }
            }
        }
        span {class:"editor-panel-hint","Base color"}
    }}
}

#[component]
pub(crate) fn PatternPreview(
    settings:Option<CanvasPattern>,source:Option<String>,color:u32,enabled:bool,mut error:Signal<String>,
) -> Element {
    let mut evaluator=use_signal(||None::<document::Eval>);
    let config=serde_json::json!({"settings":settings,"source":source,"color":color,"enabled":enabled});
    use_effect(use_reactive!(|(config)| {
        let current=evaluator().unwrap_or_else(|| {
            let mut current=document::eval(include_str!("../../../../assets/canvas-pattern.js"));
            spawn(async move {while let Ok(message)=current.recv::<String>().await {error.set(message);}});
            evaluator.set(Some(current));current
        });
        let mut config=config;
        config["pending"]=serde_json::json!(editor_commands::editor_edits_pending());
        let _=current.send(config);
    }));
    use_drop(move ||{if let Some(current)=evaluator(){let _=current.send(serde_json::json!({"stop":true}));}});
    rsx! {canvas {id:"editor-preview-pattern",class:"editor-preview-pattern",aria_hidden:true}}
}
