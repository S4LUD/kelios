use super::*;

#[derive(Clone,Copy,PartialEq)]
pub(super) enum SliderValueFormat { Integer, PercentMilli, SecondsMillis, Milliseconds }

fn format_slider_value(value:f64,format:SliderValueFormat)->String {
    match format {
        SliderValueFormat::Integer=>format!("{value:.0}"),
        SliderValueFormat::PercentMilli=>format!("{:.0}%",value/10.0),
        SliderValueFormat::SecondsMillis=>format!("{:.1}s",value/1000.0),
        SliderValueFormat::Milliseconds=>format!("{value:.0}ms"),
    }
}

fn slider_readout_value(authoritative:f64,draft:f64,dragging:bool,saving:bool)->f64 {
    if dragging || saving {draft}else{authoritative}
}

/// A persisted slider and its readout must share the same live draft. Keep
/// saves on commit, and return to the authoritative value after failed saves.
#[component]
pub(super) fn SettingsValueSlider(
    label:String, aria_label:String, value:f64, min:f64, max:f64, step:f64,
    format:SliderValueFormat, disabled:bool, oncommit:EventHandler<f64>,
    #[props(default)] oninput:EventHandler<f64>,
    #[props(default = false)] saving:bool,
    #[props(default = false)] live_value:bool,
) -> Element {
    let mut draft=use_signal(||value);
    let mut dragging=use_signal(||false);
    let mut own_commit=use_signal(||false);
    let saving=saving || disabled;
    use_effect(use_reactive!(|(value,saving)| {
        if !*dragging.peek() && !saving {if *draft.peek()!=value {draft.set(value);}if *own_commit.peek(){own_commit.set(false);}}
    }));
    let shown=slider_readout_value(value,draft(),dragging(),saving && own_commit() && !live_value);
    let readout=format_slider_value(shown,format);
    rsx! {label {
        span {"{label}" output {class:"settings-slider-readout",aria_live:"off","{readout}"}}
        SettingsSlider {class:"editor-adjustment-slider",aria_label,value:shown,min,max,step,disabled,
            aria_value_text:readout,
            oninput:move |value:f64| {draft.set(value);dragging.set(true);oninput.call(value);},
            oncommit:move |value:f64| {draft.set(value);dragging.set(false);own_commit.set(true);oncommit.call(value);},
        }
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn value_labels_use_the_controls_units() {
        assert_eq!(format_slider_value(1370.0,SliderValueFormat::PercentMilli),"137%");
        assert_eq!(format_slider_value(0.0,SliderValueFormat::PercentMilli),"0%");
        assert_eq!(format_slider_value(2300.0,SliderValueFormat::SecondsMillis),"2.3s");
        assert_eq!(format_slider_value(-32.0,SliderValueFormat::Integer),"-32");
        assert_eq!(format_slider_value(450.0,SliderValueFormat::Milliseconds),"450ms");
    }
    #[test]
    fn dragging_and_saving_show_the_draft_not_the_old_persisted_value() {
        for draft in [1100.0,1250.0,1800.0] {
            assert_eq!(slider_readout_value(1000.0,draft,true,false),draft);
            assert_eq!(slider_readout_value(1000.0,draft,false,true),draft);
        }
    }
    #[test]
    fn save_failure_undo_and_external_changes_restore_authoritative_readout() {
        assert_eq!(slider_readout_value(1000.0,1800.0,false,false),1000.0);
        assert_eq!(slider_readout_value(1800.0,1800.0,false,false),1800.0);
        assert_eq!(slider_readout_value(500.0,1800.0,false,false),500.0);
    }
}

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
