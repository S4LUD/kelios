use super::*;

#[component]
pub(super) fn EditorAiPanel(on_collapse: EventHandler<()>) -> Element {
    let selected_model = use_signal(|| String::from("kelios-fast"));

    rsx! {
        aside { class: "editor-ai-panel", aria_label: "Kelios AI assistant",
            header { class: "editor-ai-header",
                SettingsSelect {
                    aria_label: String::from("AI model"),
                    options: vec![
                        (String::from("kelios-fast"), String::from("Kelios Fast")),
                        (String::from("kelios-creative"), String::from("Kelios Creative")),
                        (String::from("kelios-reasoning"), String::from("Kelios Reasoning")),
                    ],
                    selected: selected_model,
                    disabled: false,
                }
                button {
                    class: "editor-panel-collapse",
                    title: "Close AI assistant",
                    aria_label: "Close AI assistant panel",
                    onclick: move |_| on_collapse.call(()),
                    PanelRightClose { size: 17, stroke_width: 2 }
                }
            }

            div { class: "editor-ai-conversation",
                div { class: "editor-ai-empty",
                    h2 { "Edit with AI" }
                    p { "Ask Kelios to refine your recording, summarize changes, or suggest a cleaner cut." }
                    div { class: "editor-ai-suggestions", aria_label: "Example prompts",
                        span { "Remove long pauses" }
                        span { "Generate captions" }
                        span { "Improve the pacing" }
                    }
                }
            }

            div { class: "editor-ai-composer",
                textarea {
                    aria_label: "Message Kelios AI",
                    placeholder: "Ask Kelios to edit your video…",
                    rows: "3"
                }
                div { class: "editor-ai-composer-footer",
                    small { "AI actions are coming soon" }
                    button { aria_label: "Send message", disabled: true,
                        ArrowUpRight { size: 17, stroke_width: 2 }
                    }
                }
            }
        }
    }
}
