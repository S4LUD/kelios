use super::*;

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
    const BLOCK_NANOS: u128 = 20_000_000;
    let mut blocks_written: u128 = 0;
    let mut frames_total: u64 = 0;
    loop {
        if paused.load(Ordering::Acquire) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            mixer.lock().unwrap().clear_queued();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let blocks_due = clock.elapsed().as_nanos() / BLOCK_NANOS;
        while blocks_written < blocks_due {
            let mono = mixer
                .lock()
                .unwrap()
                .pop_mixed(BLOCK_FRAMES)
                .unwrap_or_else(|| vec![[0.0; 2]; BLOCK_FRAMES]);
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
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let next_nanos = (blocks_written + 1) * BLOCK_NANOS;
        let remaining = next_nanos.saturating_sub(clock.elapsed().as_nanos());
        std::thread::sleep(Duration::from_nanos(remaining.min(BLOCK_NANOS) as u64));
    }
    let received = mixer.lock().unwrap().received();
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
    format: OutputFormat,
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
                    format,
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
        if paused.load(Ordering::Acquire) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            mixer.lock().unwrap().clear_queued();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let blocks_due = clock.elapsed().as_nanos() / BLOCK_NANOS;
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
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let remaining =
            ((blocks_written + 1) * BLOCK_NANOS).saturating_sub(clock.elapsed().as_nanos());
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
