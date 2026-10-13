use super::*;

#[component]
pub(super) fn AudioSettings(
    active: bool,
    recording: bool,
    busy: Signal<bool>,
    mic: Signal<bool>,
    mic_devices: Signal<Vec<AudioDevice>>,
    mic_device: Signal<String>,
    mic_level: Signal<f32>,
    mic_gain: Signal<u32>,
    voice_processing: Signal<String>,
    noise_suppression: Signal<String>,
    system: Signal<bool>,
    sys_devices: Signal<Vec<AudioDevice>>,
    system_device: Signal<String>,
    system_level: Signal<f32>,
    system_gain: Signal<u32>,
) -> Element {
    let mut mic = mic;
    let mic_device = mic_device;
    let mut mic_gain = mic_gain;
    let mut voice_processing = voice_processing;
    let mut system = system;
    let system_device = system_device;
    let mut system_gain = system_gain;
    let refresh=use_context::<audio_device_refresh::AudioDeviceRefresh>();
    use_effect(move||{if active {refresh.request();}});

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
            SettingsSelect {
                aria_label: "Microphone source",
                options: audio_device_options(&mic_devices.read()),
                selected: mic_device,
                on_open:move |_|refresh.request(),
                unavailable_label:"Selected microphone unavailable",
                disabled: busy() || recording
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
                SettingsSlider {
                    class: "volume-slider",
                    aria_label: "Microphone recording volume",
                    min: 0.0,
                    max: 200.0,
                    step: 1.0,
                    value: f64::from(mic_gain()),
                    disabled: busy() || recording || !*mic.read(),
                    oninput: move |value: f64| mic_gain.set(value.round() as u32),
                    oncommit: move |_value: f64| {},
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
                        "studio" => "Noise reduction, voice leveling, EQ, and compression after recording.",
                        _ => "Noise reduction after recording. Original audio is kept.",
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
         div { class: "format-row voice-processing-row",
            div { class: "setting-copy",
                span { class: "format-label", "Noise suppression" }
                span { class: "setting-note setting-note-wrap", "Processes your microphone after recording, entirely offline." }
            }
            SettingsSelect {
                aria_label: "Noise suppression model",
                options: vec![("rnnoise".into(), "RNNoise".into()), ("deepfilternet3".into(), "DeepFilterNet3".into())],
                selected: noise_suppression,
                disabled: busy() || recording || voice_processing.read().as_str() == "off",
            }
         }
         super::microphone_test::MicrophoneTest { active, recording, mic_device, mic_gain, voice_processing, noise_suppression }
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
            SettingsSelect {
                aria_label: "System audio source",
                options: audio_device_options(&sys_devices.read()),
                selected: system_device,
                on_open:move |_|refresh.request(),
                unavailable_label:"Selected output unavailable",
                disabled: busy() || recording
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
                SettingsSlider {
                    class: "volume-slider",
                    aria_label: "System audio recording volume",
                    min: 0.0,
                    max: 200.0,
                    step: 1.0,
                    value: f64::from(system_gain()),
                    disabled: busy() || recording || !*system.read(),
                    oninput: move |value: f64| system_gain.set(value.round() as u32),
                    oncommit: move |_value: f64| {},
                }
                output { class: "volume-value", "{system_gain}%" }
            }
        }
         }


    }
}

fn audio_device_options(devices: &[AudioDevice]) -> Vec<(String, String)> {
    let mut options = vec![(String::new(), String::from("System default"))];
    options.extend(
        devices
            .iter()
            .map(|device| (device.id.clone(), device.name.clone())),
    );
    options
}
