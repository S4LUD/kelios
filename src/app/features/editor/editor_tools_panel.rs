use super::*;
use lucide_dioxus::ChevronRight;

#[path = "editor_tools/rail.rs"]
mod rail;
#[path = "editor_tools/text_panel.rs"]
mod text_panel;
#[path = "editor_tools/elements_panel.rs"]
mod elements_panel;
#[path = "editor_tools/element_controls.rs"]
mod element_controls;
#[path = "editor_tools/asset_library.rs"]
mod asset_library;
#[path = "editor_tools/audio_controls.rs"]
mod audio_controls;
#[path = "editor_tools/captions_panel.rs"]
mod captions_panel;

pub(super) use rail::{EditorToolRail, EditorToolRailSkeleton};
pub(super) use element_controls::ElementControls;
pub(super) use audio_controls::AudioClipControls;
use rail::{EDITOR_TOOL_TABS, tool_icon};
use text_panel::EditorTextPanel;
use elements_panel::EditorElementsPanel;
use asset_library::EditorAssetLibrary;
use captions_panel::TranscriptEditorPanel;
#[cfg(test)]
use element_controls::element_slider_visual;

#[derive(Clone, PartialEq)]
struct HistoryRestoreRequest {
    undo: bool,
    steps: usize,
    label: String,
}

fn tool_description(tool: &str) -> &'static str {
    match tool {
        "captions" => "Import, correct, and show timed captions in the video.",
        "audio" => "Add music, sound effects, and additional audio tracks.",
        "elements" => "Add shapes, stickers, images, and visual overlays.",
        _ => "Imported video, images, and recordings will appear here.",
    }
}

#[component]
pub(super) fn EditorToolsPanel(
    active_tool: Signal<String>,
    video_adjustment_draft: Signal<Option<kelios_project::VideoAdjustments>>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip: Signal<String>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    on_collapse: EventHandler<()>,
) -> Element {
    let mut active_tool = active_tool;
    use_effect(move || {
        let _selected_tool = active_tool();
        #[cfg(target_arch = "wasm32")]
        if let Some(body) = web_sys::window().and_then(|window| window.document())
            .and_then(|document| document.get_element_by_id("editor-tools-body")) {
            body.set_scroll_top(0);
        }
    });
    let mut canvas_padding_preview = use_signal(|| None::<u8>);
    let mut canvas_padding_dragging = use_signal(|| false);
    use_effect(move || {
        let padding = session.read().as_ref().map(|active| active.project.output_canvas.padding_percent);
        if canvas_padding_preview().is_some() && !canvas_padding_dragging()
            && (canvas_padding_preview() == padding || editor_commands::editor_idle_revision().is_some()) {
            canvas_padding_preview.set(None);
        }
    });
    let mut history_state = use_signal(EditorHistoryState::default);
    let mut pending_history_restore = use_signal(|| None::<HistoryRestoreRequest>);
    use_future(move || async move {
        loop {
            if active_tool() == "history"
                && let Ok(history) = serde_wasm_bindgen::from_value::<EditorHistoryState>(
                    invoke("get_editor_history_state", JsValue::UNDEFINED).await,
                )
            {
                history_state.set(history);
            }
            sleep_ms(300).await;
        }
    });
    let active_label = EDITOR_TOOL_TABS
        .iter()
        .find(|(value, _)| *value == active_tool())
        .map(|(_, label)| *label)
        .unwrap_or("Media");
    let history = history_state();
    let project_key=session.read().as_ref().map(|active|format!("{}-{}",active.output_path,active.native_session_id().unwrap_or_default())).unwrap_or_default();
    let transcript = session
        .read()
        .as_ref()
        .and_then(|active| active.project.transcripts.first().cloned());

    rsx! {
        aside { class: "editor-tools-panel", aria_label: "Editor library",
            if active_tool().is_empty() {
            div { class: "editor-tools-heading",
                strong { "Tools" }
                creator_tools::CreatorTools {session,can_undo,can_redo,playing,playhead_seconds}
                button { class:"editor-panel-collapse", r#type:"button", title:"Close editor tools", aria_label:"Close editor tools panel",
                    onclick:move |_|on_collapse.call(()), PanelLeftClose {size:17,stroke_width:2}
                }
            }
            nav { class: "settings-menu editor-tools-menu", aria_label: "Editor tools",
                for (value, label) in EDITOR_TOOL_TABS {
                    button {
                        class: "settings-menu-button",
                        r#type: "button",
                        title: "{label}",
                        onclick: move |_| {
                            active_tool.set(String::from(value));
                        },
                        {tool_icon(value)}
                        span { "{label}" }
                        ChevronRight { size: 16, stroke_width: 2 }
                    }
                }
            }
            } else {
            section { class: "editor-tools-content", aria_live: "polite",
                header {
                    h2 { "{active_label}" }
                    button {
                        class: "editor-panel-collapse",
                        title: "Close editor tools",
                        aria_label: "Close editor tools panel",
                        onclick: move |_| on_collapse.call(()),
                        PanelLeftClose { size: 17, stroke_width: 2 }
                    }
                }
                div { id: "editor-tools-body", class: "editor-tools-body",
                if active_tool() == "captions" {
                    TranscriptEditorPanel {
                        transcript,
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playing,
                        playhead_seconds,
                    }
                } else if matches!(active_tool().as_str(), "media" | "audio") {
                    if active_tool()=="audio" {
                        narration_creator::NarrationTrigger {}
                        voice_enhancement::VoiceEnhancement {session,can_undo,can_redo}
                    }
                    EditorAssetLibrary {
                        kind: active_tool(),
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playhead_seconds,
                        selected_clip,
                    }
                } else if active_tool() == "text" {
                    EditorTextPanel {session,busy,error,can_undo,can_redo,playhead_seconds,selected_clip}
                } else if active_tool() == "elements" {
                    EditorElementsPanel {
                        session,
                        busy,
                        error,
                        can_undo,
                        can_redo,
                        playhead_seconds,
                    }
                } else if active_tool() == "enhance" {
                    editor_video_adjustments::VideoAdjustmentPanel {
                        key:"adjustments-{project_key}",
                        session, draft: video_adjustment_draft, busy, error, can_undo, can_redo,
                    }
                } else if active_tool() == "filters" {
                    editor_video_adjustments::FilterPanel {key:"filters-{project_key}",session,busy,error,can_undo,can_redo}
                } else if active_tool() == "transitions" {
                    editor_transitions::TransitionPanel {key:"transitions-{project_key}",session,selected_clip,busy,error,can_undo,can_redo}
                } else if active_tool() == "canvas" {
                    if let Some(active) = session.read().as_ref() {
                        {
                            let canvas = active.project.output_canvas;
                            let shown_padding = canvas_padding_preview().unwrap_or(canvas.padding_percent);
                            rsx! { div { class: "editor-canvas-panel",
                                p { "Choose a frame and fill the empty space around your video." }
                                div { class: "editor-canvas-aspects",
                                    for (aspect, label) in [
                                        (kelios_project::OutputAspect::Source, "Source"),
                                        (kelios_project::OutputAspect::Wide, "16:9"),
                                        (kelios_project::OutputAspect::Square, "1:1"),
                                        (kelios_project::OutputAspect::Portrait, "9:16"),
                                    ] {
                                        button {
                                            class: if canvas.aspect == aspect { "selected" } else { "" },
                                            aria_pressed: canvas.aspect == aspect,
                                            onclick: move |_| submit_editor_edit(
                                                EditOperation::PatchOutputCanvas { aspect: Some(aspect), background_rgb: None, padding_percent: None },
                                                session, busy, error, can_undo, can_redo,
                                            ),
                                            "{label}"
                                        }
                                    }
                                    }
                                }
                                div {class:"editor-canvas-background",
                                    canvas_reels::ReelsControls {session,busy,error,can_undo,can_redo}
                                    if !canvas.reels_enabled() {
                                    canvas_framing::CanvasFramingControls {key:"canvas-framing-{active.output_path}",settings:canvas.framing,session,busy,error,can_undo,can_redo}
                                    canvas_follow::FollowControls {session,busy,error,can_undo,can_redo}
                                    canvas_background::CanvasBackgroundControls {settings:canvas.ambient,session,busy,error,can_undo,can_redo,
                                        padding_percent:shown_padding,
                                        on_padding_input:move |value:f64| {
                                            canvas_padding_preview.set(Some(value.round() as u8));
                                            canvas_padding_dragging.set(true);
                                        },
                                        on_padding_commit:move |value:f64| {
                                            canvas_padding_dragging.set(false);
                                            submit_editor_edit(EditOperation::PatchOutputCanvas {aspect:None,background_rgb:None,padding_percent:Some(value.round() as u8)},session,busy,error,can_undo,can_redo);
                                        },
                                        color_controls:rsx! {
                                    color_wheel::ColorWheel {key:"canvas-color-{active.output_path}",value:canvas.background_rgb,disabled:busy(),saving:editor_commands::editor_edits_pending(),
                                        oncommit:move |rgb|submit_editor_edit(EditOperation::PatchOutputCanvas {aspect:None,background_rgb:Some(rgb),padding_percent:None},session,busy,error,can_undo,can_redo)}
                                        }
                                    }
                                }
                            } }
                        }
                    }
                } else if active_tool() == "history" {
                    div { class: "editor-history-panel",
                        if history.undo.is_empty() && history.redo.is_empty() {
                            div { class: "editor-history-empty",
                                Clock3 { size: 24, stroke_width: 2 }
                                strong { "No edits yet" }
                                p { "Your project changes will appear here." }
                            }
                        } else {
                            div { class: "editor-history-list",
                                if !history.undo.is_empty() {
                                    p { class: "editor-history-section-label", "Applied" }
                                    for (index, entry) in history.undo.iter().rev().enumerate() {
                                        {
                                            let label = entry.label.clone();
                                            let steps = index + 1;
                                            rsx! { button {
                                            class: if index == 0 { "editor-history-entry latest" } else { "editor-history-entry" },
                                            disabled: busy(),
                                            title: "Undo through this change",
                                            onclick: move |_| pending_history_restore.set(Some(HistoryRestoreRequest {
                                                undo: true,
                                                steps,
                                                label: label.clone(),
                                            })),
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { if index == 0 { "Tap to undo" } else { "Undo through this change" } }
                                            }
                                        } }
                                        }
                                    }
                                }
                                if !history.redo.is_empty() {
                                    p { class: "editor-history-section-label", "Undone" }
                                    for (index, entry) in history.redo.iter().rev().enumerate() {
                                        {
                                            let label = entry.label.clone();
                                            let steps = index + 1;
                                            rsx! { button { class: "editor-history-entry undone",
                                            disabled: busy(),
                                            title: "Redo through this change",
                                            onclick: move |_| pending_history_restore.set(Some(HistoryRestoreRequest {
                                                undo: false,
                                                steps,
                                                label: label.clone(),
                                            })),
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { "Tap to redo" }
                                            }
                                        } }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(request) = pending_history_restore() {
                        div { class: "editor-history-confirm-layer",
                            button {
                                class: "editor-history-confirm-backdrop",
                                aria_label: "Cancel history restore",
                                onclick: move |_| pending_history_restore.set(None),
                            }
                            section {
                                class: "editor-history-confirm",
                                role: "alertdialog",
                                aria_modal: "true",
                                h3 { if request.undo { "Undo changes?" } else { "Redo changes?" } }
                                p {
                                    if request.steps == 1 {
                                        if request.undo {
                                            "Undo “{request.label}”?"
                                        } else {
                                            "Redo “{request.label}”?"
                                        }
                                    } else if request.undo {
                                        {format!(
                                            "Undo “{}” and {} newer changes?",
                                            request.label,
                                            request.steps - 1,
                                        )}
                                    } else {
                                        {format!(
                                            "Redo “{}” and {} earlier undone changes?",
                                            request.label,
                                            request.steps - 1,
                                        )}
                                    }
                                }
                                div { class: "editor-history-confirm-actions",
                                    button {
                                        onclick: move |_| pending_history_restore.set(None),
                                        "Cancel"
                                    }
                                    button {
                                        class: "confirm",
                                        onclick: move |_| {
                                            pending_history_restore.set(None);
                                            submit_editor_history_restore(
                                                request.undo,
                                                request.steps,
                                                EditorHistoryRestoreSignals {
                                                    session,
                                                    busy,
                                                    error,
                                                    can_undo,
                                                    can_redo,
                                                    selected_clip,
                                                },
                                            );
                                        },
                                        if request.undo { "Undo" } else { "Redo" }
                                    }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "editor-tools-empty",
                        span { class: "editor-tools-empty-icon", aria_hidden: "true",
                            {tool_icon(&active_tool())}
                        }
                        strong { "No {active_label.to_lowercase()} yet" }
                        p { "{tool_description(&active_tool())}" }
                        span { class: "editor-tools-coming-soon", "Coming soon" }
                    }
                }
                }
            }
            }
        }
    }
}

#[cfg(test)]
mod live_element_tests {
    use super::*;
    #[test]
    fn live_slider_changes_preserve_other_pending_fields_and_commit_patch() {
        let original=VisualAdjustment::default();
        let x=element_slider_visual(original,"x",250.0);
        let y=element_slider_visual(x,"y",-300.0);
        let rotated=element_slider_visual(y,"rotation",45.0);
        assert_eq!(rotated.position_x_milli,250);assert_eq!(rotated.position_y_milli,-300);
        assert_eq!(rotated.rotation_milli_degrees,45_000);
        assert_eq!(rotated.opacity_milli,original.opacity_milli);
        assert_ne!(kelios_project::ElementVisualPatch::between(original,rotated),kelios_project::ElementVisualPatch::between(rotated,rotated));
    }
}
