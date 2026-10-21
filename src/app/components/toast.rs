use super::*;

/// Shared notification chrome. Callers own dismissal and any action state.
#[component]
pub(super) fn AppToast(
    title: String,
    on_close: EventHandler<()>,
    #[props(default)] is_error: bool,
    #[props(default)] closing:bool,
    children: Element,
) -> Element {
    rsx! {
        aside {
            "data-toast-closing":closing.to_string(),
            class: if is_error { "toast app-toast editor-error-toast" } else { "toast app-toast" },
            role: if is_error { "alert" } else { "status" }, aria_atomic: "true",
            button {
                class: "toast-close", r#type: "button",
                title: "Dismiss", aria_label: "Dismiss notification",
                onclick: move |_| on_close.call(()),
                X { class: "toast-close-icon", size: 15, stroke_width: 3 }
            }
            b { "{title}" }
            {children}
        }
    }
}

#[component]
pub(super) fn ErrorToast(message: String, on_close: EventHandler<()>) -> Element {
    rsx! {
        AppToast { title: "Couldn’t complete that action", is_error: true, on_close,
            p { class: "editor-error-toast-message", "{message}" }
        }
    }
}
