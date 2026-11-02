use super::*;
#[path = "editor_ai_chat.rs"]
mod chat;
#[path = "editor_ai_setup.rs"]
mod setup;

#[component]
pub(super) fn EditorAiPanel(
    on_collapse: EventHandler<()>,
    active: bool,
    session: Signal<Option<EditorSessionInfo>>,
    comparison: Signal<Option<EditorSessionInfo>>,
    comparison_time: Signal<f64>,
    playing: Signal<bool>,
    playhead: Signal<f64>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    selected_clip: Signal<String>,
) -> Element {
    let mut show_setup = use_signal(|| false);
    let mut history=use_context_provider(||chat::HistoryActions {action:Signal::new(None),busy:Signal::new(true),has_messages:Signal::new(false)});
    let mut history_selection=use_signal(||"history".to_owned());
    rsx! {
        aside { class: "editor-ai-panel", aria_label: "Kelios AI assistant",
            header { class: "editor-ai-header",
                if show_setup() {
                    button {
                        class: "editor-panel-collapse",
                        title: "Back to editing",
                        aria_label: "Back to editing",
                        onclick: move |_| show_setup.set(false),
                        ArrowLeft { size: 17, stroke_width: 2 }
                    }
                }
                strong { "Assistant" }
                if !show_setup() {
                    div {class:"editor-ai-history-picker",
                        SettingsSelect {aria_label:"Chat history".to_owned(),selected:history_selection,disabled:(history.busy)(),leading_icon:Some(rsx!{Clock3 {size:17,stroke_width:2}}),options:vec![("export".into(),"Export chat".into()),("import".into(),"Import chat".into())],on_change:move|action|{history_selection.set("history".into());history.action.set(Some(action));}}
                    }
                }
                if !show_setup() {
                    button {
                        class: "editor-panel-collapse",
                        title: "Connection settings",
                        aria_label: "Open AI model settings",
                        onclick: move |_| show_setup.set(true),
                        Settings { size: 17, stroke_width: 2 }
                    }
                }
                button {
                    class: "editor-panel-collapse",
                    title: "Close AI assistant",
                    aria_label: "Close AI assistant panel",
                    onclick: move |_| on_collapse.call(()),
                    PanelLeftClose { size: 17, stroke_width: 2 }
                }
            }

            div { class: if show_setup(){"editor-ai-conversation setup"}else{"editor-ai-conversation chat"},
                if show_setup() {setup::AiConnectionSetup {active}}
                div {style:if show_setup(){"display:none"}else{"display:contents"},chat::AiEditorChat {active:active&&!show_setup(),session,comparison,comparison_time,playing,playhead,can_undo,can_redo,selected_clip}}
            }
        }
    }
}
