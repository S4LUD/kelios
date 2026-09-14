use super::*;

#[component]
pub(super) fn AudioSettings(
    recording: bool,
    busy: Signal<bool>,
    mic: Signal<bool>,
    mic_devices: Signal<Vec<AudioDevice>>,
    mic_device: Signal<String>,
    mic_level: Signal<f32>,
    mic_gain: Signal<u32>,
    voice_processing: Signal<String>,
    system: Signal<bool>,
    sys_devices: Signal<Vec<AudioDevice>>,
    system_device: Signal<String>,
    system_level: Signal<f32>,
    system_gain: Signal<u32>,
) -> Element {
    let mut mic = mic;
    let mut mic_device = mic_device;
    let mut mic_gain = mic_gain;
    let mut voice_processing = voice_processing;
    let mut system = system;
    let mut system_device = system_device;
    let mut system_gain = system_gain;

    rsx! {
        section {
            class: "settings-panel",
            div {
                class: "panel-heading",
                h3 { "Audio" }
                p { "Microphone and system sound sources" }
            }
         div {
            class: "format-row",
            span { class: "format-label", "Microphone" }
            div {
                class: "segmented",
                button {
                    class: if *mic.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| mic.set(true),
                    "On"
                }
                button {
                    class: if !*mic.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| mic.set(false),
                    "Off"
                }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "Mic source" }
            div {
                class: "picker-wrap",
                select {
                    class: "picker",
                    disabled: busy() || recording,
                    onchange: move |e| mic_device.set(e.value()),
                    option { value: "", selected: mic_device.read().is_empty(), "System default" }
                    for d in mic_devices.read().iter() {
                        option {
                            value: "{d.id}",
                            selected: *mic_device.read() == d.id,
                            "{d.name}"
                        }
                    }
                }
                ChevronDown { class: "picker-chevron", size: 14, stroke_width: 2 }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "Mic level" }
            div { class: "meter",
                for i in 0..12u32 {
                    span {
                        class: if displayed_audio_level(*mic_level.read()) * 12.0 > i as f32 {
                            if i >= 9 { "seg-on hot" } else { "seg-on" }
                        } else {
                            ""
                        }
                    }
                }
            }
        }
         div {
            class: "format-row",
            div { class: "setting-copy",
                span { class: "format-label", "Microphone volume" }
                span { class: "setting-note", "Recorded input gain" }
            }
            div { class: "volume-control",
                input {
                    class: "volume-slider",
                    r#type: "range",
                    min: "0",
                    max: "200",
                    step: "1",
                    value: "{mic_gain}",
                    disabled: busy() || recording || !*mic.read(),
                    aria_label: "Microphone recording volume",
                    oninput: move |event| {
                        if let Ok(value) = event.value().parse::<u32>() {
                            mic_gain.set(value.min(200));
                        }
                    }
                }
                output { class: "volume-value", "{mic_gain}%" }
            }
        }
         div {
            class: "format-row voice-processing-row",
            div {
                class: "setting-copy",
                span { class: "format-label", "Voice processing" }
                span {
                    class: "setting-note setting-note-wrap",
                    {match voice_processing.read().as_str() {
                        "off" => "Raw microphone audio without processing.",
                        "studio" => "AI noise removal, automatic leveling, speech EQ, and compression.",
                        _ => "AI noise removal and automatic voice leveling.",
                    }}
                }
            }
            div {
                class: "segmented voice-processing-options",
                button {
                    class: if voice_processing.read().as_str() == "off" { "seg active" } else { "seg" },
                    disabled: busy() || recording || !*mic.read(),
                    onclick: move |_| voice_processing.set(String::from("off")),
                    "Off"
                }
                button {
                    class: if voice_processing.read().as_str() == "standard" { "seg active" } else { "seg" },
                    disabled: busy() || recording || !*mic.read(),
                    onclick: move |_| voice_processing.set(String::from("standard")),
                    "Standard"
                }
                button {
                    class: if voice_processing.read().as_str() == "studio" { "seg active" } else { "seg" },
                    disabled: busy() || recording || !*mic.read(),
                    onclick: move |_| voice_processing.set(String::from("studio")),
                    "Studio"
                }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "System audio" }
            div {
                class: "segmented",
                button {
                    class: if *system.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| system.set(true),
                    "On"
                }
                button {
                    class: if !*system.read() { "seg active" } else { "seg" },
                    disabled: busy() || recording,
                    onclick: move |_| system.set(false),
                    "Off"
                }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "System audio source" }
            div {
                class: "picker-wrap",
                select {
                    class: "picker",
                    disabled: busy() || recording,
                    onchange: move |e| system_device.set(e.value()),
                    option { value: "", selected: system_device.read().is_empty(), "System default" }
                    for d in sys_devices.read().iter() {
                        option {
                            value: "{d.id}",
                            selected: *system_device.read() == d.id,
                            "{d.name}"
                        }
                    }
                }
                ChevronDown { class: "picker-chevron", size: 14, stroke_width: 2 }
            }
        }
         div {
            class: "format-row",
            span { class: "format-label", "System audio level" }
            div {
                class: if *system.read() { "meter" } else { "meter disabled" },
                aria_label: "Live system audio level",
                for i in 0..12u32 {
                    span {
                        class: if displayed_audio_level(*system_level.read()) * 12.0 > i as f32 {
                            if i >= 9 { "seg-on hot" } else { "seg-on" }
                        } else {
                            ""
                        }
                    }
                }
            }
        }
         div {
            class: "format-row",
            div { class: "setting-copy",
                span { class: "format-label", "System audio volume" }
                span { class: "setting-note", "Recorded input gain" }
            }
            div { class: "volume-control",
                input {
                    class: "volume-slider",
                    r#type: "range",
                    min: "0",
                    max: "200",
                    step: "1",
                    value: "{system_gain}",
                    disabled: busy() || recording || !*system.read(),
                    aria_label: "System audio recording volume",
                    oninput: move |event| {
                        if let Ok(value) = event.value().parse::<u32>() {
                            system_gain.set(value.min(200));
                        }
                    }
                }
                output { class: "volume-value", "{system_gain}%" }
            }
        }
         }


    }
}
