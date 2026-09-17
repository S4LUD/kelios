use super::*;

#[component]
pub(super) fn SettingsSelect(
    aria_label: String,
    options: Vec<(String, String)>,
    selected: Signal<String>,
    disabled: bool,
) -> Element {
    let mut open = use_signal(|| false);
    let mut selected = selected;
    let selected_label = options
        .iter()
        .find(|(value, _)| value == &*selected.read())
        .map(|(_, label)| label.as_str())
        .unwrap_or("Choose an option")
        .to_owned();

    rsx! {
        div { class: if open() { "picker-wrap custom-picker open" } else { "picker-wrap custom-picker" },
            button {
                class: "custom-picker-trigger",
                r#type: "button",
                aria_label: "{aria_label}",
                aria_haspopup: "listbox",
                aria_expanded: open(),
                disabled,
                onclick: move |_| open.toggle(),
                span { title: "{selected_label}", "{selected_label}" }
                ChevronDown { size: 15, stroke_width: 2 }
            }
            if open() {
                button {
                    class: "custom-picker-dismiss",
                    r#type: "button",
                    tabindex: "-1",
                    aria_label: "Close {aria_label}",
                    onclick: move |_| open.set(false)
                }
                div { class: "custom-picker-menu", role: "listbox", aria_label: "{aria_label}",
                    for (value, label) in options {
                        button {
                            class: if value == *selected.read() { "custom-picker-option selected" } else { "custom-picker-option" },
                            r#type: "button",
                            role: "option",
                            aria_selected: value == *selected.read(),
                            onclick: {
                                let value = value.clone();
                                move |_| {
                                    selected.set(value.clone());
                                    open.set(false);
                                }
                            },
                            span { "{label}" }
                            if value == *selected.read() {
                                Circle { size: 8, fill: "currentColor", stroke_width: 0 }
                            }
                        }
                    }
                }
            }
        }
    }
}
