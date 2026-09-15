use super::*;

#[component]
pub(super) fn RecorderRail(workspace: Signal<String>, error: Signal<String>) -> Element {
    let mut workspace = workspace;
    let mut error = error;

    rsx! {
        aside { class: "editor-rail recorder-rail",
            div { class: "editor-brand", img { src: asset!("/assets/kelios.svg"), alt: "Kelios" } }
            nav { class: "editor-rail-nav", aria_label: "Kelios workspace",
                button {
                    class: if workspace.read().as_str() == "recorder" { "editor-rail-tab active" } else { "editor-rail-tab" },
                    aria_current: if workspace.read().as_str() == "recorder" { "page" } else { "false" },
                    onclick: move |_| workspace.set(String::from("recorder")),
                    span { class: "editor-rail-icon", Video { size: 22, stroke_width: 2 } }
                    small { "Record" }
                }
                button {
                    class: "editor-rail-tab",
                    onclick: move |_| async move {
                        let args = serde_wasm_bindgen::to_value(&WorkspaceArgs { editor: true }).unwrap();
                        let raw = invoke("set_main_workspace", args).await;
                        match serde_wasm_bindgen::from_value::<Ack>(raw) {
                            Ok(response) if response.ok => workspace.set(String::from("editor")),
                            Ok(response) => error.set(response.error.unwrap_or_else(|| String::from("could not open editor"))),
                            Err(_) => error.set(String::from("unexpected editor response")),
                        }
                    },
                    span { class: "editor-rail-icon", Clapperboard { size: 22, stroke_width: 2 } }
                    small { "Editor" }
                }
            }
            div { class: "editor-rail-spacer" }
            nav { class: "editor-rail-nav editor-rail-nav-bottom", aria_label: "Settings and help",
                button {
                    class: if workspace.read().as_str() == "settings" { "editor-rail-tab active" } else { "editor-rail-tab" },
                    aria_current: if workspace.read().as_str() == "settings" { "page" } else { "false" },
                    onclick: move |_| workspace.set(String::from("settings")),
                    span { class: "editor-rail-icon", Settings { size: 21, stroke_width: 2 } }
                    small { "Settings" }
                }
                div { class: "editor-rail-tab editor-rail-placeholder", aria_disabled: "true",
                    span { class: "editor-rail-icon", CircleQuestionMark { size: 21, stroke_width: 2 } }
                    small { "Help" }
                }
            }
        }
    }
}
