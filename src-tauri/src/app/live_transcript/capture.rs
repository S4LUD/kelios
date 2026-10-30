use super::*;
use kelios_transcript_worker::Packet;
pub(super) fn validate(options: &Options) -> Result<(), String> {
    let (outputs, inputs) =
        kelios_audio::try_list_devices().map_err(|_| "Could not enumerate audio devices.")?;
    for (enabled, id, devices, label) in [
        (
            options.microphone,
            &options.microphone_device,
            &inputs,
            "microphone",
        ),
        (
            options.system,
            &options.system_device,
            &outputs,
            "meeting audio output",
        ),
    ] {
        if enabled
            && (devices.is_empty()
                || id
                    .as_ref()
                    .filter(|id| !id.is_empty())
                    .is_some_and(|id| !devices.iter().any(|d| &d.id == id)))
        {
            return Err(format!(
                "The selected {label} is unavailable. Choose another device."
            ));
        }
    }
    Ok(())
}
struct Capture {
    stop: Arc<AtomicBool>,
    joins: Vec<JoinHandle<()>>,
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for join in self.joins.drain(..) {
            let _ = join.join();
        }
    }
}
/// Stateful anti-alias filter before 48-to-16-kHz decimation. A box average
/// alone aliases high-frequency meeting audio into the speech band.
struct Mono {
    taps: [f32; 63],
    history: [f32; 63],
    index: usize,
    phase: usize,
    primed: bool,
}
impl Mono {
    fn new() -> Self {
        let mut taps = [0.0; 63];
        for (i, tap) in taps.iter_mut().enumerate() {
            let x = i as f64 - 31.0;
            let sinc = if x == 0.0 {
                0.3
            } else {
                (std::f64::consts::PI * 0.3 * x).sin() / (std::f64::consts::PI * x)
            };
            let window = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / 62.0).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * i as f64 / 62.0).cos();
            *tap = (sinc * window) as f32;
        }
        let sum = taps.iter().sum::<f32>();
        for tap in &mut taps {
            *tap /= sum;
        }
        Self {
            taps,
            history: [0.0; 63],
            index: 0,
            phase: 0,
            primed: false,
        }
    }
    fn convert(&mut self, samples: &[[f32; 2]]) -> Vec<f32> {
        let mut output = Vec::with_capacity(samples.len() / 3 + 1);
        for frame in samples {
            let value = (frame[0] + frame[1]) * 0.5;
            let value = if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            if !self.primed {
                self.history.fill(value);
                self.primed = true;
            }
            self.history[self.index] = value;
            self.index = (self.index + 1) % 63;
            self.phase += 1;
            if self.phase == 3 {
                self.phase = 0;
                let value = self
                    .taps
                    .iter()
                    .enumerate()
                    .map(|(i, tap)| tap * self.history[(self.index + 62 - i) % 63])
                    .sum::<f32>();
                output.push(value.clamp(-1.0, 1.0));
            }
        }
        output
    }
}
pub(super) fn run(
    options: Options,
    control: Arc<Control>,
    state: Shared,
    id: String,
    send: crossbeam_channel::Sender<Packet>,
) -> Result<(), String> {
    let mixer = Arc::new(Mutex::new(kelios_audio::Mixer::new(
        options.system,
        options.microphone,
    )));
    let stop = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let mic_level = kelios_audio::shared_level();
    let system_level = kelios_audio::shared_level();
    let sources = kelios_audio::spawn_live_audio_capture(
        kelios_audio::AudioSources {
            system: options.system,
            mic: options.microphone,
            system_device: options.system_device.filter(|id| !id.is_empty()),
            mic_device: options.microphone_device.filter(|id| !id.is_empty()),
            voice_processing: kelios_audio::VoiceProcessing::Off,
        },
        mixer.clone(),
        stop.clone(),
        paused.clone(),
        mic_level.clone(),
        system_level.clone(),
    )
    .map_err(|error| format!("Could not start transcript audio: {error}"))?;
    let microphone_error = sources.microphone_error;
    let system_error = sources.system_error;
    let capture = Capture {
        stop,
        joins: sources.joins,
    };
    let mut next = Instant::now() + Duration::from_millis(100);
    let mut elapsed = 0;
    let mut was_paused = false;
    let mut mic_resampler = Mono::new();
    let mut system_resampler = Mono::new();
    let started = Instant::now();
    while !control.stop.load(Ordering::Acquire) && !control.cancel.load(Ordering::Acquire) {
        let now = Instant::now();
        if now < next {
            std::thread::sleep((next - now).min(Duration::from_millis(20)));
            continue;
        }
        if now.duration_since(next) > Duration::from_millis(400) {
            return Err("Audio capture fell behind. The transcript was stopped to avoid silently losing speech. Close heavy tasks and start a new transcript.".into());
        }
        next += Duration::from_millis(100);
        let is_paused = control.paused.load(Ordering::Acquire);
        paused.store(is_paused, Ordering::Release);
        if is_paused {
            if !was_paused {
                loop {
                    let stems = {
                        let mut mixer = mixer.lock().unwrap();
                        let (a, b) = mixer.buffered();
                        let count = a.max(b).min(4800);
                        if count == 0 {
                            break;
                        }
                        mixer.pop_stems(count).unwrap()
                    };
                    elapsed += stems.0.len() as u64 / 48;
                    send.send_timeout(
                        Packet {
                            at_ms: elapsed,
                            mic: mic_resampler.convert(&stems.1),
                            system: system_resampler.convert(&stems.0),
                            flush: false,
                        },
                        Duration::from_secs(2),
                    )
                    .map_err(|_| {
                        "Speech recognition fell behind while pausing. Finalized text was kept."
                            .to_owned()
                    })?;
                }
                send.send_timeout(
                    Packet {
                        at_ms: elapsed,
                        flush: true,
                        ..Default::default()
                    },
                    Duration::from_secs(2),
                )
                .map_err(|_| {
                    "Speech recognition fell behind. Your finalized text was kept.".to_owned()
                })?;
                if let Some(document) = state.lock().unwrap().document.as_mut() {
                    document.elapsed_ms = elapsed;
                }
            }
            mixer.lock().unwrap().clear_queued();
            was_paused = true;
            continue;
        }
        if was_paused {
            mixer.lock().unwrap().clear_queued();
            was_paused = false;
            mic_resampler = Mono::new();
            system_resampler = Mono::new();
        }
        let (system, mic, received) = {
            let mut mixer = mixer.lock().unwrap();
            let stems = mixer
                .pop_stems(4800)
                .ok_or("No live audio sources are enabled.")?;
            (stems.0, stems.1, mixer.received())
        };
        elapsed += 100;
        send.try_send(Packet {at_ms:elapsed,mic:mic_resampler.convert(&mic),system:system_resampler.convert(&system),flush:false})
            .map_err(|_|"Speech recognition cannot keep up with live audio on this device. Your finalized transcript was kept. Try a single audio source and close heavy tasks.".to_owned())?;
        let mut state = state.lock().unwrap();
        if state.document.as_ref().is_none_or(|doc| doc.id != id) {
            break;
        }
        state.document.as_mut().unwrap().elapsed_ms = elapsed;
        state.mic_level = kelios_audio::load_level(&mic_level);
        state.system_level = kelios_audio::load_level(&system_level);
        state.warning = microphone_error.lock().unwrap().clone().or_else(||system_error.lock().unwrap().clone()).or_else(||if options.microphone
            && received.1 == 0
            && started.elapsed() > Duration::from_secs(5)
        {
            Some("No microphone audio received. Check microphone permissions and the selected device.".into())
        } else {
            None
        });
    }
    drop(capture);
    // Stop closes the physical sources first, then retains packets captured
    // since the final regular tick before allowing EOF to flush recognition.
    if !control.cancel.load(Ordering::Acquire) && !control.paused.load(Ordering::Acquire) {
        loop {
            let stems = {
                let mut mixer = mixer.lock().unwrap();
                let (a, b) = mixer.buffered();
                let count = a.max(b).min(4800);
                if count == 0 {
                    break;
                }
                mixer.pop_stems(count).unwrap()
            };
            elapsed += stems.0.len() as u64 / 48;
            send.send_timeout(
                Packet {
                    at_ms: elapsed,
                    mic: mic_resampler.convert(&stems.1),
                    system: system_resampler.convert(&stems.0),
                    flush: false,
                },
                Duration::from_secs(2),
            )
            .map_err(|_| {
                "The remaining audio could not be sent to recognition. Finalized text was kept."
                    .to_owned()
            })?;
        }
        if let Some(document) = state.lock().unwrap().document.as_mut() {
            document.elapsed_ms = elapsed;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_resampling_keeps_sources_mono_finite_and_at_16khz() {
        assert!(Mono::new()
            .convert(&vec![[0.5, 0.5]; 4800])
            .iter()
            .all(|s| (*s - 0.5).abs() < 0.00001));
        assert!(Mono::new()
            .convert(&vec![[f32::NAN, 1.0]; 4800])
            .iter()
            .all(|s| s.is_finite()));
        let tone = |hz: f32| {
            let source = (0..4800)
                .map(|n| {
                    let s = (2.0 * std::f32::consts::PI * hz * n as f32 / 48000.0).sin();
                    [s, s]
                })
                .collect::<Vec<_>>();
            let output = Mono::new().convert(&source);
            (output[100..].iter().map(|s| s * s).sum::<f32>() / 1500.0).sqrt()
        };
        assert!(
            tone(1000.0) > 0.6 && tone(12000.0) < 0.01,
            "High frequencies must not alias into speech"
        );
    }
}
