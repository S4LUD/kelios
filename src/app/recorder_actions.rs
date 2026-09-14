use super::*;

#[derive(Clone, Copy)]
pub(super) struct RecorderActionState {
    pub(super) busy: Signal<bool>,
    pub(super) error: Signal<String>,
    pub(super) done: Signal<Option<RecordingDone>>,
    pub(super) format: Signal<String>,
    pub(super) fps: Signal<String>,
    pub(super) capture_target: Signal<String>,
    pub(super) mic: Signal<bool>,
    pub(super) system: Signal<bool>,
    pub(super) mic_device: Signal<String>,
    pub(super) system_device: Signal<String>,
    pub(super) mic_gain: Signal<u32>,
    pub(super) system_gain: Signal<u32>,
    pub(super) voice_processing: Signal<String>,
    pub(super) corner: Signal<String>,
    pub(super) separate_media: Signal<bool>,
    pub(super) live_preview: Signal<bool>,
    pub(super) saved_path: Signal<String>,
    pub(super) status: Signal<StatusInfo>,
}

pub(super) async fn start_recording(mut state: RecorderActionState) {
    state.busy.set(true);
    state.error.set(String::new());
    state.done.set(None);
    state.saved_path.set(String::new());
    'countdown: for value in (1..=3).rev() {
        let overlay_args = serde_wasm_bindgen::to_value(&CountdownOverlayArgs { value }).unwrap();
        let overlay_raw = invoke("show_countdown_overlay", overlay_args).await;
        match serde_wasm_bindgen::from_value::<Ack>(overlay_raw) {
            Ok(ack) if ack.ok => {}
            Ok(ack) => {
                state.error.set(
                    ack.error
                        .unwrap_or_else(|| String::from("could not show countdown")),
                );
                state.busy.set(false);
                return;
            }
            Err(_) => {
                state
                    .error
                    .set(String::from("unexpected countdown response"));
                state.busy.set(false);
                return;
            }
        }
        for _ in 0..10 {
            sleep_ms(100).await;
            let raw = invoke("get_countdown_state", JsValue::UNDEFINED).await;
            let skipped = serde_wasm_bindgen::from_value::<CountdownState>(raw)
                .map(|countdown| countdown.skipped)
                .unwrap_or(false);
            if skipped {
                break 'countdown;
            }
        }
    }
    let _ = invoke("hide_countdown_overlay", JsValue::UNDEFINED).await;
    sleep_ms(100).await;

    let mic_device = state.mic_device.read().clone();
    let system_device = state.system_device.read().clone();
    let voice_processing = state.voice_processing.read().clone();
    let args = serde_wasm_bindgen::to_value(&StartArgs {
        format: &state.format.read().clone(),
        fps: &state.fps.read().clone(),
        capture_target: (!state.capture_target.read().is_empty())
            .then(|| state.capture_target.read().clone()),
        mic: *state.mic.read(),
        system: *state.system.read(),
        mic_device: (!mic_device.is_empty()).then_some(mic_device),
        system_device: (!system_device.is_empty()).then_some(system_device),
        mic_gain: *state.mic_gain.read() as f32 / 100.0,
        system_gain: *state.system_gain.read() as f32 / 100.0,
        voice_processing: &voice_processing,
        corner: state.corner.read().clone(),
        separate_media: *state.separate_media.read(),
        live_preview: *state.live_preview.read(),
    })
    .unwrap();
    let raw = invoke("start_recording", args).await;
    match serde_wasm_bindgen::from_value::<StartResp>(raw) {
        Ok(response) if response.ok => {}
        Ok(response) => state.error.set(
            response
                .error
                .unwrap_or_else(|| String::from("failed to start")),
        ),
        Err(_) => state
            .error
            .set(String::from("unexpected response from engine")),
    }
    state.busy.set(false);
}

pub(super) async fn toggle_recording_pause(mut state: RecorderActionState) {
    state.busy.set(true);
    state.error.set(String::new());
    let command = if state.status.read().paused {
        "resume_recording"
    } else {
        "pause_recording"
    };
    match serde_wasm_bindgen::from_value::<Ack>(invoke(command, JsValue::UNDEFINED).await) {
        Ok(ack) if ack.ok => {}
        Ok(ack) => state.error.set(
            ack.error
                .unwrap_or_else(|| String::from("recording control failed")),
        ),
        Err(_) => state
            .error
            .set(String::from("unexpected recording control response")),
    }
    state.busy.set(false);
}

pub(super) async fn stop_recording(mut state: RecorderActionState) {
    state.busy.set(true);
    state.error.set(String::new());
    let raw = invoke("stop_recording", JsValue::UNDEFINED).await;
    match serde_wasm_bindgen::from_value::<StopResp>(raw) {
        Ok(StopResp { ok: true, .. }) => {}
        Ok(StopResp {
            ok: false,
            error: Some(message),
            ..
        }) => state.error.set(message),
        _ => state
            .error
            .set(String::from("unexpected response from engine")),
    }
    state.busy.set(false);
}
