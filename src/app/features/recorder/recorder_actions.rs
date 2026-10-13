use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct RecorderActionState {
    pub(super) busy: Signal<bool>,
    pub(super) error: Signal<String>,
    pub(super) done: Signal<Option<RecordingDone>>,
    pub(super) format: Signal<String>,
    pub(super) fps: Signal<String>,
    pub(super) capture_target: Signal<String>,
    pub(super) capture_region: Signal<Option<CaptureRegionSelection>>,
    pub(super) mic: Signal<bool>,
    pub(super) system: Signal<bool>,
    pub(super) mic_device: Signal<String>,
    pub(super) system_device: Signal<String>,
    pub(super) camera_device: Signal<String>,
    pub(super) mic_gain: Signal<u32>,
    pub(super) system_gain: Signal<u32>,
    pub(super) voice_processing: Signal<String>,
    pub(super) noise_suppression: Signal<String>,
    pub(super) corner: Signal<String>,
    pub(super) separate_media: Signal<bool>,
    pub(super) live_preview: Signal<bool>,
    pub(super) auto_zoom_enabled: Signal<bool>,
    pub(super) auto_zoom_intensity: Signal<String>,
    pub(super) auto_zoom_motion: Signal<String>,
    pub(super) countdown_seconds: Signal<u64>,
    pub(super) saved_path: Signal<String>,
}

pub(super) async fn start_recording(mut state: RecorderActionState) {
    state.busy.set(true);
    state.error.set(String::new());
    state.done.set(None);
    state.saved_path.set(String::new());
    // Area capture is an immediate, one-shot action. Consume it before the
    // countdown so later clicks on Record use the persistent display/window.
    let capture_region = state.capture_region.read().clone();
    state.capture_region.set(None);
    'countdown: for value in (1..=*state.countdown_seconds.read()).rev() {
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
    let camera_device = state.camera_device.read().clone();
    let voice_processing = state.voice_processing.read().clone();
    let noise_suppression = state.noise_suppression.read().clone();
    let auto_zoom_intensity = state.auto_zoom_intensity.read().clone();
    let auto_zoom_motion = state.auto_zoom_motion.read().clone();
    let args = serde_wasm_bindgen::to_value(&StartArgs {
        format: &state.format.read().clone(),
        fps: &state.fps.read().clone(),
        capture_target: (!state.capture_target.read().is_empty())
            .then(|| state.capture_target.read().clone()),
        capture_region,
        mic: *state.mic.read(),
        system: *state.system.read(),
        mic_device: (!mic_device.is_empty()).then_some(mic_device),
        system_device: (!system_device.is_empty()).then_some(system_device),
        camera_device: (!camera_device.is_empty()).then_some(camera_device),
        mic_gain: *state.mic_gain.read() as f32 / 100.0,
        system_gain: *state.system_gain.read() as f32 / 100.0,
        voice_processing: &voice_processing,
        noise_suppression: &noise_suppression,
        corner: state.corner.read().clone(),
        separate_media: *state.separate_media.read(),
        live_preview: *state.live_preview.read(),
        auto_zoom_enabled: *state.auto_zoom_enabled.read(),
        auto_zoom_intensity: &auto_zoom_intensity,
        auto_zoom_motion: &auto_zoom_motion,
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
