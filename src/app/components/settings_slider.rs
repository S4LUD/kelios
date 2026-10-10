use super::*;

/// Keep the thumb under the pointer while a persisted setting is being saved.
/// `oninput` is for immediate local feedback; `oncommit` is for durable edits.
#[component]
pub(super) fn SettingsSlider(
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    class: String,
    aria_label: String,
    #[props(default)] aria_value_text: String,
    disabled: bool,
    oninput: EventHandler<f64>,
    oncommit: EventHandler<f64>,
) -> Element {
    let mut draft = use_signal(|| value);
    let mut last_external = use_signal(|| value);
    let mut was_disabled = use_signal(|| disabled);
    let mut dragging = use_signal(|| false);
    // A server response, undo, or project switch may change the authoritative
    // value. Ordinary parent renders with the same value must not reset a drag.
    if (value - last_external()).abs() > f64::EPSILON {
        last_external.set(value);
        if !dragging() {
            draft.set(value);
        }
    }
    if was_disabled() != disabled {
        let finished_save = was_disabled() && !disabled;
        was_disabled.set(disabled);
        if finished_save && (draft() - value).abs() > f64::EPSILON {
            // A failed save leaves the authoritative value unchanged.
            draft.set(value);
        }
    }
    let fill = if max > min {
        ((draft() - min) * 100.0 / (max - min)).clamp(0.0, 100.0)
    } else {
        0.0
    };
    rsx! {
        input {
            class: "settings-slider {class}",
            style: "--settings-slider-fill: {fill:.2}%;",
            r#type: "range",
            min: "{min}",
            max: "{max}",
            step: "{step}",
            value: "{draft}",
            aria_label: "{aria_label}",
            aria_valuetext: if aria_value_text.is_empty(){None}else{Some(aria_value_text)},
            disabled,
            oninput: move |event| {
                if let Ok(next) = event.value().parse::<f64>() {
                    if next.is_finite() {
                        let next = next.clamp(min, max);
                        dragging.set(true);
                        draft.set(next);
                        oninput.call(next);
                    }
                }
            },
            onchange: move |event| {
                if let Ok(next) = event.value().parse::<f64>() {
                    if next.is_finite() {
                        let next = next.clamp(min, max);
                        dragging.set(false);
                        draft.set(next);
                        oncommit.call(next);
                    }
                }
            }
        }
    }
}
