use super::*;
use base64::Engine;
#[path = "microphone_sample_player.rs"]
mod sample_player;
use sample_player::MicrophoneSamplePlayer;

#[derive(Deserialize)]
struct TestResponse<T> {
    ok: bool,
    data: Option<T>,
    error: Option<String>,
}
#[derive(Deserialize)]
struct TestStatus {
    phase: String,
    elapsed_ms: u64,
    error: Option<String>,
}

async fn test_command<T: serde::de::DeserializeOwned>(
    command: &str,
    args: serde_json::Value,
) -> Result<T, String> {
    let args = serde_wasm_bindgen::to_value(&args)
        .map_err(|_| "Could not start audio test.".to_string())?;
    let response = serde_wasm_bindgen::from_value::<TestResponse<T>>(invoke(command, args).await)
        .map_err(|_| "Unexpected audio test response.".to_string())?;
    if response.ok {
        response
            .data
            .ok_or_else(|| "Audio test response was empty.".into())
    } else {
        Err(response
            .error
            .unwrap_or_else(|| "Audio test failed.".into()))
    }
}
async fn test_control(command: &str, args: serde_json::Value) -> Result<(), String> {
    let args = serde_wasm_bindgen::to_value(&args)
        .map_err(|_| "Could not control audio test.".to_string())?;
    let response = serde_wasm_bindgen::from_value::<Ack>(invoke(command, args).await)
        .map_err(|_| "Unexpected audio test response.".to_string())?;
    if response.ok {
        Ok(())
    } else {
        Err(response
            .error
            .unwrap_or_else(|| "Audio test failed.".into()))
    }
}

fn test_request_id() -> Result<String, String> {
    let global = js_sys::global();
    let crypto = js_sys::Reflect::get(&global, &JsValue::from_str("crypto"))
        .map_err(|_| "Could not start microphone test.")?;
    let random = js_sys::Reflect::get(&crypto, &JsValue::from_str("randomUUID"))
        .map_err(|_| "Could not start microphone test.")?;
    let random = random
        .dyn_into::<js_sys::Function>()
        .map_err(|_| "Could not start microphone test.")?;
    random
        .call0(&crypto)
        .ok()
        .and_then(|id| id.as_string())
        .ok_or_else(|| "Could not start microphone test.".into())
}

fn sample_url(encoded: &str) -> Result<String, String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| "Could not load audio sample.")?;
    let array = js_sys::Uint8Array::from(bytes.as_slice());
    let parts = js_sys::Array::new();
    parts.push(&array);
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("audio/wav");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| "Could not load audio sample.")?;
    web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| "Could not load audio sample.".into())
}

fn clear_sample(mut url: Signal<Option<String>>) {
    pause_sample();
    if let Some(value) = url.peek().clone() {
        let _ = web_sys::Url::revoke_object_url(&value);
    }
    url.set(None);
}
fn pause_sample() {
    if let Some(document) = web_sys::window().and_then(|window| window.document())
        && let Ok(Some(element)) = document.query_selector(".mic-test-player")
        && let Ok(audio) = element.dyn_into::<web_sys::HtmlMediaElement>()
    {
        let _ = audio.pause();
    }
}

#[component]
pub(super) fn MicrophoneTest(
    active: bool,
    recording: bool,
    mic_device: Signal<String>,
    mic_gain: Signal<u32>,
    voice_processing: Signal<String>,
    noise_suppression: Signal<String>,
) -> Element {
    let mut id = use_signal(|| None::<String>);
    let mut phase = use_signal(|| "idle".to_string());
    let mut elapsed = use_signal(|| 0u64);
    let mut error = use_signal(String::new);
    let mut pending = use_signal(|| false);
    let mut sample_label = use_signal(String::new);
    let url = use_signal(|| None::<String>);
    let mut visible = use_signal(|| active);
    let mut generation = use_signal(|| 0u64);
    use_effect(use_reactive!(|(active, recording)| {
        visible.set(active);
        if !active || recording {
            let next = *generation.peek() + 1;
            generation.set(next);
            let previous = id.peek().clone();
            id.set(None);
            if let Some(id) = previous {
                wasm_bindgen_futures::spawn_local(async move {
                    let _ =
                        test_control("cancel_microphone_test", serde_json::json!({"id":id})).await;
                });
            }
            clear_sample(url);
            phase.set("idle".into());
            pending.set(false);
            error.set(String::new());
        }
    }));
    use_drop(move || {
        pause_sample();
        if let Some(id) = id.peek().clone() {
            wasm_bindgen_futures::spawn_local(async move {
                let _ = test_control("cancel_microphone_test", serde_json::json!({"id":id})).await;
            });
        }
        if let Some(value) = url.peek().clone() {
            let _ = web_sys::Url::revoke_object_url(&value);
        }
    });
    use_future(move || async move {
        loop {
            sleep_ms(200).await;
            let Some(current) = id.peek().clone() else {
                continue;
            };
            if *pending.peek() && phase.peek().as_str() == "starting" {
                continue;
            }
            if !matches!(
                phase.peek().as_str(),
                "starting" | "recording" | "stopping" | "processing"
            ) {
                continue;
            }
            let result = test_command::<TestStatus>(
                "get_microphone_test",
                serde_json::json!({"id":current}),
            )
            .await;
            if id.peek().as_ref() != Some(&current) || !visible() {
                continue;
            }
            match result {
                Ok(status) => {
                    if !accept_test_status(phase.peek().as_str(), &status.phase) {
                        continue;
                    }
                    let seconds = status.elapsed_ms / 1000;
                    if *elapsed.peek() != seconds {
                        elapsed.set(seconds);
                    }
                    if status.phase == "ready" {
                        phase.set("loading".into());
                        let encoded = test_command::<String>(
                            "take_microphone_test_audio",
                            serde_json::json!({"id":current}),
                        )
                        .await;
                        if id.peek().as_ref() != Some(&current) || !visible() {
                            continue;
                        }
                        match encoded.and_then(|encoded| sample_url(&encoded)) {
                            Ok(value) => {
                                let mut url = url;
                                url.set(Some(value));
                                phase.set("ready".into());
                            }
                            Err(message) => {
                                error.set(message);
                                phase.set("error".into());
                            }
                        }
                    } else {
                        if phase.peek().as_str() != status.phase {
                            phase.set(status.phase);
                        }
                        if let Some(message) = status.error {
                            error.set(message);
                        }
                    }
                }
                Err(message) => {
                    error.set(message);
                    phase.set("error".into());
                }
            }
        }
    });
    let working = matches!(
        phase.read().as_str(),
        "starting" | "recording" | "stopping" | "processing" | "loading"
    );
    rsx! {
        div { class: "format-row mic-test",
            div { class: "mic-test-heading",
                div { class: "setting-copy",
                    span { class: "format-label", "Test microphone" }
                    span { class: "setting-note", "Record and listen with your voice settings." }
                }
                button {
                    class: if phase.read().as_str() == "recording" { "mic-test-action mic-test-stop" } else { "mic-test-action" },
                    disabled: recording || pending() || (working && phase.read().as_str() != "recording"),
                    onclick: move |_| async move {
                        if phase.peek().as_str() == "recording" {
                            let Some(current) = id.peek().clone() else { return; };
                            pending.set(true); phase.set("stopping".into());
                            let result = test_control("stop_microphone_test", serde_json::json!({"id":current})).await;
                            if id.peek().as_ref() == Some(&current) {
                                pending.set(false);
                                let next = stop_ack_phase(phase.peek().as_str(), result.is_ok()).to_string();
                                phase.set(next);
                                if let Err(message) = result { error.set(message); }
                            }
                            return;
                        }
                        if pending() || working { return; }
                        generation += 1;
                        let request_generation = generation();
                        let request_id = match test_request_id() { Ok(value) => value, Err(message) => { error.set(message); return; } };
                        id.set(Some(request_id.clone()));
                        pending.set(true); phase.set("starting".into()); elapsed.set(0);
                        error.set(String::new()); clear_sample(url);
                        let device = mic_device.read().clone(); let mode = voice_processing.read().clone();
                        let backend = noise_suppression.read().clone();
                        sample_label.set(if mode == "off" { "Raw microphone".into() } else { format!("{} · {}", if backend == "rnnoise" { "RNNoise" } else { "DeepFilterNet3" }, if mode == "studio" { "Studio" } else { "Standard" }) });
                        let result = test_command::<String>("begin_microphone_test", serde_json::json!({"id":request_id,"device":if device.is_empty(){None}else{Some(device)},"gain":mic_gain() as f32 /100.0,"mode":mode,"backend":backend})).await;
                        if generation() != request_generation || !visible() {
                            if let Ok(id) = result { let _ = test_control("cancel_microphone_test",serde_json::json!({"id":id})).await; }
                            return;
                        }
                        pending.set(false);
                        match result {
                            Ok(value) => { id.set(Some(value)); }
                            Err(message) => { error.set(message); phase.set("error".into()); }
                        }
                    },
                    span { class: "mic-test-action-icon",
                        if phase.read().as_str() == "recording" { Square { size: 14 } }
                        else if working { span { class: "mic-test-spinner" } }
                        else { Mic { size: 15 } }
                    }
                    {match phase.read().as_str() {
                        "recording" => "Stop", "stopping" => "Stopping…",
                        "starting" => "Opening…", "processing" | "loading" => "Processing…",
                        "ready" => "Record again", _ => "Record test",
                    }}
                }
            }
            if phase.read().as_str() != "idle" {
                div { class: "mic-test-details",
                    div { class: "mic-test-status", role: "status", aria_live: "polite",
                        {match phase.read().as_str() {
                            "recording" => format!("Recording · {elapsed}s / 30s"),
                            "starting" => "Opening microphone…".into(),
                            "stopping" => "Finishing your recording…".into(),
                            "processing" | "loading" => "Cleaning up your sample…".into(),
                            "ready" => sample_label.read().clone(),
                            _ => "Sample unavailable".into(),
                        }}
                    }
                    MicrophoneSamplePlayer { source: url(), available: phase.read().as_str() == "ready" }
                }
            }
            if !error.read().is_empty() { p { class: "mic-test-error", role: "alert", "{error}" } }
        }
    }
}

fn accept_test_status(current: &str, incoming: &str) -> bool {
    if matches!(incoming, "error" | "cancelled") {
        return true;
    }
    fn rank(phase: &str) -> u8 {
        match phase {
            "starting" => 1,
            "recording" => 2,
            "stopping" => 3,
            "processing" => 4,
            "loading" => 5,
            "ready" => 6,
            _ => 0,
        }
    }
    rank(incoming) >= rank(current)
}
fn stop_ack_phase(current: &str, succeeded: bool) -> &str {
    if current == "stopping" {
        if succeeded { "processing" } else { "recording" }
    } else {
        current
    }
}

#[cfg(test)]
mod mic_test_transition_tests {
    use super::*;
    #[test]
    fn delayed_poll_cannot_restore_recording_after_stop() {
        for phase in ["stopping", "processing", "loading", "ready"] {
            assert!(!accept_test_status(phase, "recording"));
            assert!(!accept_test_status(phase, "starting"));
        }
        assert!(accept_test_status("stopping", "processing"));
        assert!(accept_test_status("processing", "ready"));
        assert!(!accept_test_status("loading", "processing"));
        assert!(!accept_test_status("ready", "loading"));
    }
    #[test]
    fn late_stop_ack_cannot_reset_ready_or_loading() {
        for phase in ["ready", "loading", "processing"] {
            assert_eq!(stop_ack_phase(phase, true), phase);
            assert_eq!(stop_ack_phase(phase, false), phase);
        }
        assert_eq!(stop_ack_phase("stopping", true), "processing");
        assert_eq!(stop_ack_phase("stopping", false), "recording");
    }
}
