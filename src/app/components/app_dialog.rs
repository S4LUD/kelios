use super::*;

/// Native modal chrome shared by editor workflows. Feature owners retain their
/// open/cancel lifecycle and work state; this component owns presentation only.
#[component]
pub(super) fn AppDialog(
    id: String,
    title: String,
    close_disabled: bool,
    on_close: EventHandler<()>,
    children: Element,
) -> Element {
    let heading_id = format!("{id}-heading");
    rsx! {
        dialog { id, class: "app-dialog", aria_labelledby: heading_id.clone(),
            onkeydown: move |event| event.stop_propagation(),
            oncancel: move |event| { event.prevent_default(); if !close_disabled { on_close.call(()); } },
            header { class: "app-dialog-heading",
                h2 { id: heading_id, "{title}" }
                button { class: "license-dialog-close", r#type: "button", aria_label: "Close dialog",
                    disabled: close_disabled, onclick: move |_| on_close.call(()),
                    X { size: 18, stroke_width: 2 }
                }
            }
            {children}
        }
    }
}
