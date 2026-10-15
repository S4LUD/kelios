use super::*;
use kelios_project::{VideoAdjustmentProperty, VideoAdjustments};

#[component]
pub(super) fn VideoAdjustmentPreview(
    adjustments: VideoAdjustments,
    error: Signal<String>,
) -> Element {
    let mut evaluator = use_signal(|| None::<document::Eval>);
    use_effect(use_reactive!(|(adjustments,)| {
        let config = serde_json::json!({
            "enabled": !adjustments.neutral(), "lut": adjustments.lut(),
            "sharpness": f64::from(adjustments.sharpness) / 200.0,
            "grain": f64::from(adjustments.grain) / 100.0 * 0.10,
            "vignette": f64::from(adjustments.vignette) / 100.0 * 0.85,
        });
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
) -> Element {
    let mut draft = draft;
    let mut dragging = use_signal(|| false);
    use_drop(move || draft.set(None));
    use_effect(move || {
        if !dragging() && draft().is_some() && editor_commands::editor_idle_revision().is_some() {
            draft.set(None);
        }
    });
    let saved = session
        .read()
        .as_ref()
        .map(|active| active.project.video_adjustments)
        .unwrap_or_default();
    let settings = draft().unwrap_or(saved);
    rsx! {
        div { class: "editor-video-adjustments",
            div { class: "editor-adjustment-toolbar",
            p { class: "editor-panel-hint", title: "Non-destructive adjustments for the video track; camera, captions, and overlays keep their own appearance.", "Video track only" }
            button { class: "editor-adjustment-reset-all", disabled: settings.neutral(),
                onclick: move |_| {
                    dragging.set(false); draft.set(Some(VideoAdjustments::default()));
                    submit_editor_edit(EditOperation::ResetVideoAdjustments, session, busy, error, can_undo, can_redo);
                }, "Reset all"
            }
            }
            for (property, label) in VideoAdjustmentProperty::ALL {
                {
                    let value = settings.get(property);
                    let display = if property == VideoAdjustmentProperty::Exposure {
                        format!("{:+.2} EV", f64::from(value) / 50.0)
                    } else { format!("{value:+}") };
                    rsx! { label { class: "editor-video-adjustment",
                        div { class: "editor-video-adjustment-label",
                            span { "{label}" }
                            small { "{display}" }
                            button { r#type: "button", title: "Reset {label}", aria_label: "Reset {label}", disabled: value == 0,
                                onclick: move |event| {
                                    event.prevent_default();
                                    let mut next = draft().unwrap_or_else(|| session.read().as_ref().map(|s| s.project.video_adjustments).unwrap_or_default());
                                    next.set(property, 0); dragging.set(false); draft.set(Some(next));
                                    submit_editor_edit(EditOperation::SetVideoAdjustment { property, value: 0 }, session, busy, error, can_undo, can_redo);
                                }, RotateCcw { size: 13, stroke_width: 2 }
                            }
                        }
                        SettingsSlider {
                            class: "editor-adjustment-slider", aria_label: label.to_owned(),
                            min: f64::from(property.minimum()), max: 100.0, step: 1.0, value: f64::from(value), disabled: false,
                            oninput: move |value: f64| {
                                let mut next = draft().unwrap_or_else(|| session.read().as_ref().map(|s| s.project.video_adjustments).unwrap_or_default());
                                next.set(property, value.round() as i16); dragging.set(true); draft.set(Some(next));
                            },
                            oncommit: move |value: f64| {
                                dragging.set(false);
                                submit_editor_edit(EditOperation::SetVideoAdjustment { property, value: value.round() as i16 }, session, busy, error, can_undo, can_redo);
                            },
                        }
                    } }
                }
            }
        }
    }
}

#[cfg(test)]
mod panel_tests {
    use super::*;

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
