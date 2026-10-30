use super::*;

/// The existing Notes/Teleprompter header, shared by recorder utilities.
#[component]
pub(super) fn RecordingUtilityHeader(
    title: String,
    on_back: EventHandler<MouseEvent>,
    actions: Element,
    #[props(default)] help: Option<String>,
    #[props(default = false)] back_disabled: bool,
) -> Element {
    rsx! {
        header {class:"settings-screen-header teleprompter-settings-header",
            div {class:"settings-back-area",
                button {class:"app-back-button",aria_label:"Back to recorder",title:"Back to recorder",disabled:back_disabled,
                    onclick:move |event|on_back.call(event),ArrowLeft {size:18,stroke_width:2}}
                div {class:"context-help-heading",h1 {"{title}"}
                    if let Some(help)=help {InfoHint {label:title,text:help}}
                }
            }
            div {class:"settings-save-area teleprompter-header-actions",{actions}}
        }
    }
}

/// Notes' compact draggable header and close control, without an app titlebar.
#[component]
pub(super) fn RecordingUtilityOverlayHeader(
    title: String,
    icon: Element,
    hide_label: String,
    on_close: EventHandler<MouseEvent>,
) -> Element {
    rsx! {header {class:"recording-utility-header",
        div {class:"recording-utility-drag-handle notes-drag-handle","data-tauri-drag-region":"deep",title:format!("Drag to move {title}"),
            {icon} span {"{title}"}}
        button {class:"recording-utility-close","data-tauri-drag-region":"false",title:hide_label.clone(),aria_label:hide_label,
            onclick:move |event|on_close.call(event),X {size:16,stroke_width:2}}
    }}
}
