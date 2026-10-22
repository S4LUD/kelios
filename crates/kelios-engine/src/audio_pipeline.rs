use super::*;

fn audio_blocks_due(elapsed: Duration) -> u128 {
    elapsed.as_nanos() / 20_000_000
}

/// Drains mixed audio into a raw f32le stereo sidecar until `stop`, then
/// flushes leftovers so the mux sees the full take.
pub(super) fn run_audio_writer(
    path: PathBuf,
    mixer: Arc<Mutex<kelios_audio::Mixer>>,
    stop: Arc<AtomicBool>,
    clock: MediaClock,
    paused: Arc<AtomicBool>,
) {
    use std::io::Write;
    let mut file = match std::fs::File::create(&path) {
        Ok(f) => f,
        Err(err) => {
            info!("audio sidecar unavailable ({err}), recording video-only");
            return;
        }
    };
    const BLOCK_FRAMES: usize = 960; // 20 ms at 48 kHz
    #[cfg(target_os = "windows")]
    let (system_path, mic_path, mut system_file, mut mic_file) = {
        let base = path.with_extension("");
        let system = base.with_file_name(format!("{}-system-raw.wav", base.file_name().unwrap().to_string_lossy()));
        let mic = base.with_file_name(format!("{}-microphone-raw.wav", base.file_name().unwrap().to_string_lossy()));
        let sys_file = create_float_wav(&system).ok();
        let mic_file = create_float_wav(&mic).ok();
        (system, mic, sys_file, mic_file)
    };
    const BLOCK_NANOS: u128 = 20_000_000;
    let mut blocks_written: u128 = 0;
    let mut frames_total: u64 = 0;
    loop {
        let is_paused = paused.load(Ordering::Acquire);
        let stopping = stop.load(Ordering::Acquire);
        let blocks_due = audio_blocks_due(clock.elapsed());
        while blocks_written < blocks_due {
            #[cfg(not(target_os = "windows"))]
            let mono = mixer
                .lock()
                .unwrap()
                .pop_mixed(BLOCK_FRAMES)
                .unwrap_or_else(|| vec![[0.0; 2]; BLOCK_FRAMES]);
            #[cfg(target_os = "windows")]
            let mono = {
                let (mixed, system, mic) = mixer.lock().unwrap().pop_mixed_with_stems(BLOCK_FRAMES)
                    .unwrap_or_else(|| (vec![[0.0; 2]; BLOCK_FRAMES], vec![[0.0; 2]; BLOCK_FRAMES], vec![[0.0; 2]; BLOCK_FRAMES]));
                if let Some(stem) = system_file.as_mut() && stem.write_all(&stereo_f32_bytes(&system)).is_err() { system_file = None; let _ = std::fs::remove_file(&system_path); }
                if let Some(stem) = mic_file.as_mut() && stem.write_all(&stereo_f32_bytes(&mic)).is_err() { mic_file = None; let _ = std::fs::remove_file(&mic_path); }
                mixed
            };
            let mut bytes = Vec::with_capacity(mono.len() * 8);
            for [left, right] in &mono {
                bytes.extend_from_slice(&left.to_le_bytes());
                bytes.extend_from_slice(&right.to_le_bytes());
            }
            if let Err(err) = file.write_all(&bytes) {
                info!("audio sidecar write failed ({err}), recording video-only");
                return;
            }
            frames_total += mono.len() as u64;
            blocks_written += 1;
        }
        if is_paused {
            mixer.lock().unwrap().clear_queued();
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if stop.load(Ordering::Relaxed) {
            // Stop may arrive after we computed the running horizon.
            // Re-enter once to drain the full final clock before closing files.
            if !stopping {
                continue;
            }
            break;
        }
        let next_nanos = (blocks_written + 1) * BLOCK_NANOS;
        let remaining = next_nanos.saturating_sub(clock.elapsed().as_nanos());
        std::thread::sleep(Duration::from_nanos(remaining.min(BLOCK_NANOS) as u64));
    }
    let received = mixer.lock().unwrap().received();
    #[cfg(target_os = "windows")]
    {
        finalize_float_wav(system_file, &system_path, frames_total, received.0);
        finalize_float_wav(mic_file, &mic_path, frames_total, received.1);
    }
    if received.0 == 0 && received.1 == 0 {
        drop(file);
        let _ = std::fs::remove_file(&path);
        info!("audio devices produced no samples; recording finalized video-only");
        return;
    }
    info!(
        "audio sidecar: {:.1}s mixed ({} system + {} mic frames, {})",
        frames_total as f64 / kelios_audio::MIX_RATE as f64,
        received.0,
        received.1,
        path.display()
    );
}

pub(super) fn spawn_camera_track(
    feed: SharedCamFeed,
    out_dir: PathBuf,
    _format: OutputFormat,
    fps: u32,
    clock: MediaClock,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
) -> Result<JoinHandle<Result<Option<kelios_encode::RecordingOutput>>>> {
    std::thread::Builder::new()
        .name("kelios-camera-track".into())
        .spawn(move || {
            let first = loop {
                if let Some(frame) = latest_camera_frame(&feed) {
                    break frame;
                }
                if stop.load(Ordering::Relaxed) {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let width = first.width & !1;
            let height = first.height & !1;
            if width == 0 || height == 0 {
                return Ok(None);
            }
            let (tx, rx) = bounded::<EncodedFrame>(2);
            let encoder = kelios_encode::spawn_encoder(
                EncodeConfig {
                    width,
                    height,
                    fps,
                    out_dir,
                    recording_name: String::from("camera"),
                    // Camera mode can change mid-recording; preserve alpha
                    // from the start, including an initially opaque webcam.
                    format:OutputFormat::Webm,
                    audio_pcm: None,
                },
                rx,
            );
            let mut latest = first;
            let mut frames_sent = 0u64;
            loop {
                if let Some(frame) = latest_camera_frame(&feed) {
                    latest = frame;
                }
                if paused.load(Ordering::Acquire) {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                let due = frame_count_for_duration(clock.elapsed(), fps);
                while frames_sent < due {
                    let frame = if latest.width == width && latest.height == height {
                        Some(latest.clone())
                    } else {
                        kelios_cam::resize_bgra_frame(&latest, width, height)
                    };
                    if let Some(frame) = frame
                        && tx
                            .send(EncodedFrame {
                                data: frame.data.to_vec(),
                            })
                            .is_err()
                    {
                        return encoder.finalize().map(Some);
                    }
                    frames_sent += 1;
                }
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            drop(tx);
            encoder.finalize().map(Some)
        })
        .context("failed to spawn camera track thread")
}

fn latest_camera_frame(feed: &SharedCamFeed) -> Option<kelios_cam::CamFrame> {
    let slot = feed
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()?
        .slot
        .clone();
    slot.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_stem_writer(
    system_path: PathBuf,
    mic_path: PathBuf,
    write_system: bool,
    write_mic: bool,
    mixer: Arc<Mutex<kelios_audio::Mixer>>,
    stop: Arc<AtomicBool>,
    clock: MediaClock,
    paused: Arc<AtomicBool>,
) {
    use std::io::Write;
    let mut system_file = write_system
        .then(|| create_float_wav(&system_path))
        .transpose()
        .ok()
        .flatten();
    let mut mic_file = write_mic
        .then(|| create_float_wav(&mic_path))
        .transpose()
        .ok()
        .flatten();
    const BLOCK_FRAMES: usize = 960;
    const BLOCK_NANOS: u128 = 20_000_000;
    let mut blocks_written = 0u128;
    let mut frames_total = 0u64;
    loop {
        let is_paused = paused.load(Ordering::Acquire);
        let stopping = stop.load(Ordering::Acquire);
        let blocks_due = audio_blocks_due(clock.elapsed());
        while blocks_written < blocks_due {
            let (system, mic) = mixer
                .lock()
                .unwrap()
                .pop_stems(BLOCK_FRAMES)
                .unwrap_or_else(|| (vec![[0.0; 2]; BLOCK_FRAMES], vec![[0.0; 2]; BLOCK_FRAMES]));
            if let Some(file) = system_file.as_mut()
                && file.write_all(&stereo_f32_bytes(&system)).is_err()
            {
                system_file = None;
                let _ = std::fs::remove_file(&system_path);
            }
            if let Some(file) = mic_file.as_mut()
                && file.write_all(&stereo_f32_bytes(&mic)).is_err()
            {
                mic_file = None;
                let _ = std::fs::remove_file(&mic_path);
            }
            frames_total += BLOCK_FRAMES as u64;
            blocks_written += 1;
        }
        if is_paused {
            mixer.lock().unwrap().clear_queued();
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if stop.load(Ordering::Relaxed) {
            if !stopping {
                continue;
            }
            break;
        }
        let remaining = ((blocks_written + 1) * BLOCK_NANOS)
            .saturating_sub(clock.elapsed().as_nanos());
        std::thread::sleep(Duration::from_nanos(remaining.min(BLOCK_NANOS) as u64));
    }
    let received = mixer.lock().unwrap().received();
    finalize_float_wav(system_file, &system_path, frames_total, received.0);
    finalize_float_wav(mic_file, &mic_path, frames_total, received.1);
}

pub(super) fn stereo_f32_bytes(frames: &[[f32; 2]]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(frames.len() * 8);
    for [left, right] in frames {
        bytes.extend_from_slice(&left.to_le_bytes());
        bytes.extend_from_slice(&right.to_le_bytes());
    }
    bytes
}

pub(super) fn create_float_wav(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut file = std::fs::File::create(path)?;
    write_float_wav_header(&mut file, 0)?;
    Ok(file)
}

pub(super) fn finalize_float_wav(
    mut file: Option<std::fs::File>,
    path: &std::path::Path,
    frames: u64,
    received: u64,
) {
    use std::io::{Seek, SeekFrom};
    if received == 0 {
        drop(file);
        let _ = std::fs::remove_file(path);
        return;
    }
    if let Some(file) = file.as_mut() {
        let data_bytes = frames.saturating_mul(8).min(u32::MAX as u64) as u32;
        if file.seek(SeekFrom::Start(0)).is_ok() {
            let _ = write_float_wav_header(file, data_bytes);
        }
    }
}

pub(super) fn write_float_wav_header(
    file: &mut std::fs::File,
    data_bytes: u32,
) -> std::io::Result<()> {
    use std::io::Write;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&kelios_audio::MIX_RATE.to_le_bytes());
    header.extend_from_slice(&(kelios_audio::MIX_RATE * 8).to_le_bytes());
    header.extend_from_slice(&8u16.to_le_bytes());
    header.extend_from_slice(&32u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    file.write_all(&header)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_audio_writer_uses_the_full_source_clock() {
        assert_eq!(audio_blocks_due(Duration::from_millis(60)), 3);
        assert_eq!(audio_blocks_due(Duration::from_millis(120)), 6);
    }

    #[test]
    fn raw_mixed_and_stem_writers_commit_the_full_frozen_timeline() {
        for stems in [false, true] {
            let id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let directory =
                std::env::temp_dir().join(format!("kelios-dfn-writer-{}-{id}", std::process::id()));
            std::fs::create_dir(&directory).unwrap();
            let mixed = directory.join("mixed.pcm");
            let system = directory.join("system.wav");
            let mic = directory.join("microphone.wav");
            let mixer = Arc::new(Mutex::new(kelios_audio::Mixer::new(true, true)));
            {
                let mut mix = mixer.lock().unwrap();
                mix.push_sys(&vec![[0.2; 2]; 9600]);
                mix.push_mic(&vec![[0.1; 2]; 9600]);
            }
            let clock = MediaClock::stopped();
            clock.start();
            let stop = Arc::new(AtomicBool::new(false));
            let worker = {
                let mixer = mixer.clone();
                let clock = clock.clone();
                let stop = stop.clone();
                let mixed = mixed.clone();
                let system = system.clone();
                let mic = mic.clone();
                std::thread::spawn(move || {
                    let paused = Arc::new(AtomicBool::new(false));
                    if stems {
                        run_stem_writer(system, mic, true, true, mixer, stop, clock, paused);
                    } else {
                        run_audio_writer(mixed, mixer, stop, clock, paused);
                    }
                })
            };
            std::thread::sleep(Duration::from_millis(120));
            clock.pause();
            let expected = (clock.elapsed().as_nanos() / 20_000_000) as usize * 960 * 8;
            stop.store(true, Ordering::Release);
            worker.join().unwrap();
            for (path, header, value) in if stems {
                vec![(&system, 44, 0.2f32), (&mic, 44, 0.1f32)]
            } else {
                vec![(&mixed, 0, 0.3f32)]
            } {
                let bytes = std::fs::read(path).unwrap();
                assert_eq!(
                    bytes.len(),
                    expected + header,
                    "lookahead must not truncate the final audio blocks"
                );
                let first = f32::from_le_bytes(bytes[header..header + 4].try_into().unwrap());
                assert!(
                    (first - value).abs() < 1e-6,
                    "buffering must not prepend model-delay silence"
                );
                std::fs::remove_file(path).unwrap();
            }
            if !stems {
                for name in ["mixed-system-raw.wav", "mixed-microphone-raw.wav"] {
                    let path = directory.join(name);
                    let bytes = std::fs::read(&path).unwrap();
                    assert_eq!(bytes.len(), expected + 44);
                    std::fs::remove_file(path).unwrap();
                }
            }
            std::fs::remove_dir(directory).unwrap();
        }
    }

    fn camera_slot(sequence: u64) -> kelios_cam::CamSlot {
        Arc::new(Mutex::new(Some(kelios_cam::CamFrame {
            data: Arc::from(vec![0u8; 16]),
            width: 2,
            height: 2,
            sequence,
        })))
    }

    #[test]
    fn camera_track_reads_from_the_replacement_feed_slot() {
        let feed = Arc::new(Mutex::new(Some(CamFeed {
            slot: camera_slot(1),
            placement: CameraPlacement::Corner(kelios_focus::PipCorner::BottomRight),
            pip_width: None,
            shape: CameraShape::Rectangle,
        })));
        assert_eq!(latest_camera_frame(&feed).unwrap().sequence, 1);

        feed.lock().unwrap().as_mut().unwrap().slot = camera_slot(2);
        assert_eq!(latest_camera_frame(&feed).unwrap().sequence, 2);
    }
}
