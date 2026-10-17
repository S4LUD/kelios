use super::*;

#[component]
pub(super) fn TranscriptEditorPanel(
    transcript: Option<TranscriptTrack>,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
) -> Element {
    let import_busy = use_signal(|| false);
    let mut caption_text = use_signal(String::new);
    let mut caption_start = use_signal(|| String::from("0.0"));
    let mut caption_end = use_signal(|| String::from("3.0"));
    let mut caption_error = use_signal(String::new);
    let has_transcript = transcript.is_some();
    let caption_count = transcript.as_ref().map_or(0, |track| track.segments.len());
    let captions_enabled = session
        .read()
        .as_ref()
        .is_some_and(|active| active.project.captions_enabled);
    rsx! {
        div { class: "editor-transcript-panel",
            automatic_captions::AutomaticCaptions {session,can_undo,can_redo}
            div { class: "editor-transcript-toolbar",
                div {
                    strong { if has_transcript {"{caption_count} captions"}else{"Your captions"} }
                    small { if has_transcript {"Edit text and timing on the timeline."}else{"Import a file or add a caption below."} }
                }
                button {
                    class: "editor-transcript-import",
                    disabled: import_busy(),
                    onclick: move |_| submit_editor_transcript_import(
                        session, import_busy, error, can_undo, can_redo,
                    ),
                    title:"Import SRT/VTT captions. Importing replaces existing captions.",
                    if transcript.is_some() { "Replace file" } else { "Import file" }
                }
            }
            details { class: "editor-caption-create", open: !has_transcript,
                summary { "Add a caption" }
            div { class: "editor-manual-caption-form",
                label { "Text",
                    input {
                        r#type: "text",
                        maxlength: "1000",
                        value: "{caption_text}",
                        placeholder: "Write a caption…",
                        oninput: move |event| caption_text.set(event.value()),
                    }
                }
                div { class: "editor-manual-caption-timing",
                    label { "Start (seconds)",
                        input {
                            r#type: "number", min: "0", step: "0.1",
                            value: "{caption_start}",
                            oninput: move |event| caption_start.set(event.value()),
                        }
                    }
                    label { "End (seconds)",
                        input {
                            r#type: "number", min: "0", step: "0.1",
                            value: "{caption_end}",
                            oninput: move |event| caption_end.set(event.value()),
                        }
                    }
                }
                div { class: "editor-manual-caption-actions",
                    button {
                        class: "editor-caption-playhead",
                        title: "Start caption at playhead",
                        onclick: move |_| {
                            let duration = session.read().as_ref().map(|active| active.project.duration_seconds()).unwrap_or(0.0);
                            let start = playhead_seconds().clamp(0.0, duration);
                            caption_start.set(format!("{start:.1}"));
                            caption_end.set(format!("{:.1}", (start + 3.0).min(duration)));
                        },
                        "Use playhead"
                    }
                    button {
                        class: "app-primary-action",
                        disabled: busy()||caption_text().trim().is_empty(),
                        onclick: move |_| {
                            let start = caption_start().parse::<f64>().ok();
                            let end = caption_end().parse::<f64>().ok();
                            let text = caption_text();
                            let duration = session.read().as_ref().map(|active| active.project.duration_seconds()).unwrap_or(0.0);
                            match (start, end) {
                                (Some(start), Some(end)) if start.is_finite() && end.is_finite()
                                    && start >= 0.0 && end > start && end <= duration
                                    && !text.trim().is_empty() && text.len() <= 1_000 => {
                                        caption_error.set(String::new());
                                        submit_editor_edit(
                                            EditOperation::AddCaption {
                                                start_ticks: kelios_project::seconds_to_ticks(start),
                                                end_ticks: kelios_project::seconds_to_ticks(end),
                                                text,
                                            },
                                            session, busy, error, can_undo, can_redo,
                                        );
                                    }
                                _ => caption_error.set(String::from("Enter caption text and valid start/end times within the video.")),
                            }
                        },
                        "Add caption"
                    }
                }
                if !caption_error().is_empty() {
                    p { class: "editor-caption-form-error", "{caption_error}" }
                }
            }
            }
            if has_transcript {
                div { class: "editor-caption-output-row",
                    span { "Show in video" }
                    div {class:"segmented app-choice-switch",role:"group",aria_label:"Show captions in video",
                        for (enabled,label) in [(true,"On"),(false,"Off")] {
                            button {class:if captions_enabled==enabled {"seg active"}else{"seg"},aria_pressed:captions_enabled==enabled,disabled:busy(),
                                onclick:move |_|submit_editor_edit(EditOperation::SetCaptionsEnabled{enabled},session,busy,error,can_undo,can_redo),"{label}"}
                        }
                    }
                }
                caption_timeline::CaptionStyleControls {session,busy,error,can_undo,can_redo}
                p {class:"editor-panel-hint","Double-click a caption on the timeline to edit its words or timing."}
            } else {
                p { class: "editor-panel-hint", "Manual captions appear in the preview and export." }
            }
        }
    }
}
