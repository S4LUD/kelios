use super::*;

// The same five rates as the previous picker; no continuous/custom speed edits.
const TRACK_SPEED_STEPS: [(&str, u16); 5] = [
    ("0.25×", 250),
    ("0.5×", 500),
    ("1×", 1000),
    ("2×", 2000),
    ("3×", 3000),
];

#[component]
pub(crate) fn TrackSpeedPicker(
    value: Option<u16>,
    disabled: bool,
    on_select: EventHandler<u16>,
    scope_label: Option<String>,
) -> Element {
    let scope_label = scope_label.unwrap_or_else(|| "Video speed".to_owned());
    let initial = TRACK_SPEED_STEPS
        .iter()
        .position(|(_, speed)| Some(*speed) == value)
        .unwrap_or(2);
    let mut draft = use_signal(|| initial as f64);
    let mut touched = use_signal(|| false);
    let mut previous = use_signal(|| (value, disabled));
    let old = previous();
    if value != old.0 || (old.1 && !disabled) {
        draft.set(initial as f64);
        touched.set(false);
    }
    if old != (value, disabled) {
        previous.set((value, disabled));
    }
    let index = (draft().round() as usize).min(4);
    let label = if value.is_none() && !touched() {
        "Mixed"
    } else {
        TRACK_SPEED_STEPS[index].0
    };
    rsx! {
        div {class:"timeline-speed-menu",role:"group",aria_label:scope_label.clone(),onclick:move |event|event.stop_propagation(),
            div {class:"timeline-speed-heading",strong {"{label}"}span {"{scope_label}"}}
            div {class:"timeline-speed-rail",
                SettingsSlider {value:initial as f64,min:0.0,max:4.0,step:1.0,class:"timeline-speed-slider".to_owned(),aria_label:scope_label.clone(),aria_value_text:format!("{label} speed"),disabled,
                    oninput:move |next:f64|{touched.set(true);draft.set(next);},
                    oncommit:move |next:f64|{on_select.call(TRACK_SPEED_STEPS[(next.round() as usize).min(4)].1);}
                }
                div {class:"timeline-speed-dots",aria_hidden:"true",
                    for step in 0..5 {span {class:if step==index{"active"}else{""}}}
                }
            }
        }
    }
}
