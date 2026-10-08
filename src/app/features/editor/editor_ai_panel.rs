use super::*;

#[component]
pub(super) fn EditorAiPanel(on_collapse: EventHandler<()>) -> Element {
    rsx! {
        aside { class: "editor-ai-panel", aria_label: "Kelios AI assistant",
            header { class: "editor-ai-header",
                strong { "Assistant" }
                span { class: "editor-ai-status", "Coming soon" }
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
                    span { class: "editor-ai-illustration", aria_hidden: "true", Sparkles { size: 24, stroke_width: 2 } }
                    h2 { "Your editing assistant" }
                    p { "AI editing isn’t available yet. All manual tools are ready to use in the left panel." }
                    div { class: "editor-ai-roadmap", aria_label: "Planned assistant features",
                        div { Scissors { size: 16, stroke_width: 2 } span { "Suggest cleaner cuts" } }
                        div { Captions { size: 16, stroke_width: 2 } span { "Generate captions" } }
                        div { SlidersHorizontal { size: 16, stroke_width: 2 } span { "Suggest visual improvements" } }
                    }
                }
            }
        }
    }
}
