use super::*;

const EDITOR_TOOL_TABS: [(&str, &str); 6] = [
    ("media", "Media"),
    ("captions", "Captions"),
    ("audio", "Audio"),
    ("elements", "Elements"),
    ("transitions", "Transitions"),
    ("history", "History"),
];

fn tool_icon(tool: &str) -> Element {
    match tool {
        "captions" => rsx! { Captions { size: 18, stroke_width: 2 } },
        "audio" => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        "elements" => rsx! { Image { size: 18, stroke_width: 2 } },
        "transitions" => rsx! { Sparkles { size: 18, stroke_width: 2 } },
        "history" => rsx! { Clock3 { size: 18, stroke_width: 2 } },
        _ => rsx! { Clapperboard { size: 18, stroke_width: 2 } },
    }
}

fn tool_description(tool: &str) -> &'static str {
    match tool {
        "captions" => "Generate, review, and style captions for this project.",
        "audio" => "Add music, sound effects, and additional audio tracks.",
        "elements" => "Add shapes, stickers, images, and visual overlays.",
        "transitions" => "Choose transitions between clips and scenes.",
        _ => "Imported video, images, and recordings will appear here.",
    }
}

#[component]
pub(super) fn EditorToolsPanel(
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip: Signal<String>,
) -> Element {
    let mut active_tool = use_signal(|| String::from("media"));
    let mut history_state = use_signal(EditorHistoryState::default);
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

    rsx! {
        aside { class: "editor-tools-panel", aria_label: "Editor library",
            nav { class: "editor-tools-tabs", aria_label: "Editor tools",
                for (value, label) in EDITOR_TOOL_TABS {
                    button {
                        class: if active_tool() == value { "active" } else { "" },
                        aria_pressed: active_tool() == value,
                        title: "{label}",
                        onclick: move |_| active_tool.set(String::from(value)),
                        {tool_icon(value)}
                        span { "{label}" }
                    }
                }
            }
            section { class: "editor-tools-content", aria_live: "polite",
                header {
                    h2 { "{active_label}" }
                    small { if active_tool() == "history" { "Changes" } else { "Library" } }
                }
                if active_tool() == "history" {
                    div { class: "editor-history-panel",
                        div { class: "editor-history-actions",
                            button {
                                title: "Undo last edit",
                                aria_label: "Undo last edit",
                                disabled: busy() || !can_undo(),
                                onclick: move |_| submit_editor_history_action(
                                    "undo_editor_edit", session, busy, error, can_undo, can_redo,
                                    selected_clip,
                                ),
                                Undo2 { size: 15, stroke_width: 2 }
                                span { "Undo" }
                            }
                            button {
                                title: "Redo last undone edit",
                                aria_label: "Redo last undone edit",
                                disabled: busy() || !can_redo(),
                                onclick: move |_| submit_editor_history_action(
                                    "redo_editor_edit", session, busy, error, can_undo, can_redo,
                                    selected_clip,
                                ),
                                Redo2 { size: 15, stroke_width: 2 }
                                span { "Redo" }
                            }
                        }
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
                                        div {
                                            class: if index == 0 { "editor-history-entry latest" } else { "editor-history-entry" },
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { if index == 0 { "Latest change" } else { "Applied change" } }
                                            }
                                        }
                                    }
                                }
                                if !history.redo.is_empty() {
                                    p { class: "editor-history-section-label", "Undone" }
                                    for entry in history.redo.iter().rev() {
                                        div { class: "editor-history-entry undone",
                                            span { class: "editor-history-marker" }
                                            div {
                                                strong { "{entry.label}" }
                                                small { "Available to redo" }
                                            }
                                        }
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
