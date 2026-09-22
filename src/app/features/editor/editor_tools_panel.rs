use super::*;

const EDITOR_TOOL_TABS: [(&str, &str); 5] = [
    ("media", "Media"),
    ("captions", "Captions"),
    ("audio", "Audio"),
    ("elements", "Elements"),
    ("transitions", "Transitions"),
];

fn tool_icon(tool: &str) -> Element {
    match tool {
        "captions" => rsx! { Captions { size: 18, stroke_width: 2 } },
        "audio" => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        "elements" => rsx! { Image { size: 18, stroke_width: 2 } },
        "transitions" => rsx! { Sparkles { size: 18, stroke_width: 2 } },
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
pub(super) fn EditorToolsPanel() -> Element {
    let mut active_tool = use_signal(|| String::from("media"));
    let active_label = EDITOR_TOOL_TABS
        .iter()
        .find(|(value, _)| *value == active_tool())
        .map(|(_, label)| *label)
        .unwrap_or("Media");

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
                    small { "Library" }
                }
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
