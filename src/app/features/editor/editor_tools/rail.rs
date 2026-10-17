use super::*;

pub(super) const EDITOR_TOOL_TABS: [(&str, &str); 10] = [
    ("media", "Media"),
    ("captions", "Captions"),
    ("audio", "Audio"),
    ("elements", "Elements"),
    ("text", "Text"),
    ("canvas", "Canvas"),
    ("filters", "Filters"),
    ("transitions", "Transitions"),
    ("enhance", "Enhance"),
    ("history", "History"),
];

pub(super) fn tool_icon(tool: &str) -> Element {
    match tool {
        "captions" => rsx! { Captions { size: 18, stroke_width: 2 } },
        "audio" => rsx! { AudioLines { size: 18, stroke_width: 2 } },
        "elements" => rsx! { Image { size: 18, stroke_width: 2 } },
        "text" => rsx! { lucide_dioxus::Type { size: 18, stroke_width: 2 } },
        "canvas" => rsx! { Scan { size: 18, stroke_width: 2 } },
        "filters" => rsx! { lucide_dioxus::Palette { size: 18, stroke_width: 2 } },
        "transitions" => rsx! { lucide_dioxus::ArrowRightLeft { size: 18, stroke_width: 2 } },
        "enhance" => rsx! { SlidersHorizontal { size: 18, stroke_width: 2 } },
        "history" => rsx! { Clock3 { size: 18, stroke_width: 2 } },
        _ => rsx! { Clapperboard { size: 18, stroke_width: 2 } },
    }
}

#[component]
pub(crate) fn EditorToolRailSkeleton() -> Element {
    rsx! { div { class:"editor-tool-rail editor-tool-rail-left",
        div {class:"editor-rail-brand",KeliosLogo {}}
        div {class:"editor-opening-tool",ArrowLeft {size:18} span {"Back"}}
        div {class:"editor-rail-tools",
            for (value,label) in EDITOR_TOOL_TABS {
                div {class:"editor-opening-tool",{tool_icon(value)} span {"{label}"}}
            }
        }
        div {class:"editor-rail-assistants",
            div {class:"editor-opening-tool",Sparkles {size:18} span {"AI"}}
            div {class:"editor-opening-tool",Sparkles {size:18} span {"Creator"}}
            div {class:"editor-opening-tool",lucide_dioxus::Download {size:18} span {"Export"}}
        }
    }}
}

#[component]
pub(crate) fn EditorToolRail(
    mut active_tool: Signal<String>,
    mut open: Signal<bool>,
    mut ai_open: Signal<bool>,
    on_back: EventHandler<()>,
    children: Element,
) -> Element {
    let mut element_actions = use_context::<element_editor::ElementActionContext>();
    rsx! { nav {class:"editor-tool-rail editor-tool-rail-left",aria_label:"Editor tools",
        div {class:"editor-rail-brand",role:"img",aria_label:"Kelios",KeliosLogo {}}
        button {r#type:"button",class:"editor-rail-action editor-rail-back",title:"Back to projects",aria_label:"Back to projects",
            onclick:move |_|on_back.call(()),ArrowLeft {size:18,stroke_width:2} span {"Back"}
        }
        div {class:"editor-rail-tools",
        for (value,label) in EDITOR_TOOL_TABS {
            button {r#type:"button",class:if open() && active_tool()==value {"editor-rail-action active"}else{"editor-rail-action"},
                aria_label:label,aria_pressed:open() && active_tool()==value,title:label,
                onclick:move |_|{let close=open() && active_tool()==value;if value=="text" && !(element_actions.text_busy)(){element_actions.settings_open.set(false);}ai_open.set(false);active_tool.set(value.into());open.set(!close);},
                {tool_icon(value)} span {"{label}"}
            }
        }
        }
        div {class:"editor-rail-assistants",{children}}
    }}
}
