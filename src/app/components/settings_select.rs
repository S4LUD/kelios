use super::*;

#[component]
pub(super) fn SettingsSelect(
    aria_label: String,
    options: Vec<(String, String)>,
    selected: Signal<String>,
    disabled: bool,
    #[props(default)] leading_icon: Option<Element>,
    #[props(default)] on_change: Option<EventHandler<String>>,
    #[props(default)] on_open: Option<EventHandler<()>>,
    #[props(default)] unavailable_label: Option<String>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut selected = selected;
    let selected_label = options
        .iter()
        .find(|(value, _)| value == &*selected.read())
        .map(|(_, label)| label.as_str())
        .unwrap_or(unavailable_label.as_deref().unwrap_or("Choose an option"))
        .to_owned();

    rsx! {
        div { class: if open() { "picker-wrap custom-picker open" } else { "picker-wrap custom-picker" },
            onkeydown:move |event|{if open()&&event.key()==Key::Escape {event.stop_propagation();open.set(false);}},
            button {
                class: "custom-picker-trigger",
                r#type: "button",
                aria_label: "{aria_label}",
                aria_haspopup: "listbox",
                aria_expanded: open(),
                disabled,
                onclick: move |_| {if !open() {if let Some(on_open)=on_open {on_open.call(());}}open.toggle();},
                if let Some(icon)=leading_icon {{icon}}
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
                div { class: "custom-picker-menu dropdown-menu", role: "listbox", aria_label: "{aria_label}",
                    span {class:"dropdown-title","{aria_label}"}
                    for (value, label) in options {
                        button {
                            class: "custom-picker-option dropdown-option",
                            r#type: "button",
                            role: "option",
                            aria_selected: value == *selected.read(),
                            disabled: disabled,
                            onclick: {
                                let value = value.clone();
                                move |_| {
                                    open.set(false);
                                    if *selected.peek()==value {return;}
                                    selected.set(value.clone());
                                    if let Some(on_change)=on_change {on_change.call(value.clone());}
                                }
                            },
                            span { "{label}" }
                            DropdownCheck {selected:value==*selected.read()}
                        }
                    }
                }
            }
        }
    }
}

/// A single selected indicator for every dropdown, without active row styling.
#[component]
pub(super) fn DropdownCheck(selected: bool) -> Element {
    rsx! {span {class:"dropdown-check-slot",aria_hidden:"true",if selected {Check {class:"dropdown-check",size:15,stroke_width:2}}}}
}
