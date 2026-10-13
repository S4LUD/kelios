//! File processing runs after capture, with no real-time deadlines or fallback.
use super::{MIX_RATE, NoiseSuppression, StereoFrame, VoiceProcessing, VoiceProcessor};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufWriter, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub fn process_microphone_sample(
    frames: &[StereoFrame],
    mode: VoiceProcessing,
    backend: NoiseSuppression,
    cancel: &AtomicBool,
) -> Result<Vec<StereoFrame>> {
    let mut processor = VoiceProcessor::with_backend(mode, backend)?;
    let mut output = Vec::with_capacity(frames.len());
    for chunk in frames.chunks(4800) {
        ensure!(!cancel.load(Ordering::Acquire), "Audio test cancelled");
        output.extend(processor.process(chunk)?);
    }
    output.extend(processor.finish()?);
    ensure!(
        output.len() == frames.len(),
        "Microphone processing changed sample duration"
    );
    Ok(output)
}

fn header(bytes: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(bytes + 36).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&MIX_RATE.to_le_bytes());
    out.extend_from_slice(&(MIX_RATE * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    out
}

pub fn microphone_sample_wav(frames: &[StereoFrame]) -> Result<Vec<u8>> {
    let bytes = frames
        .len()
        .checked_mul(8)
        .context("Audio sample is too large")?;
    ensure!(
        bytes <= (u32::MAX - 36) as usize,
        "Audio sample exceeds WAV capacity"
    );
    let mut output = header(bytes as u32);
    write_frames(&mut output, frames)?;
    Ok(output)
}

fn write_frames(writer: &mut impl Write, frames: &[StereoFrame]) -> Result<()> {
    for frame in frames {
        for sample in frame {
            ensure!(sample.is_finite(), "Invalid audio sample");
            writer.write_all(&sample.to_le_bytes())?;
        }
    }
    Ok(())
}

struct Stem {
    file: File,
    frames: u64,
}
impl Stem {
    fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let mut bytes = [0u8; 44];
        file.read_exact(&mut bytes)?;
        ensure!(
            &bytes[0..4] == b"RIFF" && &bytes[8..16] == b"WAVEfmt " && &bytes[36..40] == b"data",
            "Unsupported microphone WAV layout"
        );
        ensure!(
            u16::from_le_bytes(bytes[20..22].try_into()?) == 3
                && u16::from_le_bytes(bytes[22..24].try_into()?) == 2
                && u32::from_le_bytes(bytes[24..28].try_into()?) == MIX_RATE
                && u16::from_le_bytes(bytes[34..36].try_into()?) == 32,
            "Microphone WAV must be stereo float32 at 48 kHz"
        );
        let len = file.metadata()?.len();
        ensure!(
            len >= 44 && (len - 44) % 8 == 0,
            "Incomplete microphone WAV"
        );
        let declared = u32::from_le_bytes(bytes[40..44].try_into()?) as u64;
        ensure!(
            declared == len - 44,
            "Microphone WAV header does not match its samples"
        );
        Ok(Self {
            file,
            frames: declared / 8,
        })
    }
    fn read(&mut self, count: usize) -> Result<Vec<StereoFrame>> {
        let mut bytes = vec![0u8; count * 8];
        self.file.read_exact(&mut bytes)?;
        let frames = bytes
            .chunks_exact(8)
            .map(|b| {
                [
                    f32::from_le_bytes(b[..4].try_into().unwrap()),
                    f32::from_le_bytes(b[4..].try_into().unwrap()),
                ]
            })
            .collect::<Vec<_>>();
        ensure!(
            frames.iter().flatten().all(|v| v.is_finite()),
            "Invalid source audio"
        );
        Ok(frames)
    }
}

/// Creates a new derived WAV. Never overwrites the raw microphone or system
/// source. System audio is mixed only after microphone enhancement, never fed
/// through the speech model. Memory use is independent of recording duration.
pub fn process_recorded_microphone(
    source: &Path,
    destination: &Path,
    system: Option<&Path>,
    mode: VoiceProcessing,
    backend: NoiseSuppression,
) -> Result<()> {
    process_recorded_microphone_controlled(source,destination,system,mode,backend,&AtomicBool::new(false),&AtomicU64::new(0))
}
pub fn process_recorded_microphone_controlled(
    source:&Path,destination:&Path,system:Option<&Path>,mode:VoiceProcessing,backend:NoiseSuppression,
    cancel:&AtomicBool,progress:&AtomicU64,
) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire),"Voice enhancement canceled");
    ensure!(
        source != destination && system != Some(destination),
        "Cannot replace raw audio"
    );
    ensure!(!destination.exists(), "Processed audio already exists");
    let mut mic = Stem::open(source)?;
    let total_frames=mic.frames;
    let mut system = system.map(Stem::open).transpose()?;
    ensure!(
        system.as_ref().is_none_or(|s| s.frames == mic.frames),
        "Audio stems have different durations"
    );
    let bytes = mic.frames.checked_mul(8).context("Audio is too large")?;
    ensure!(
        bytes <= u64::from(u32::MAX - 36),
        "Derived audio exceeds WAV capacity; original recording is preserved"
    );
    let temporary = destination.with_extension(format!("wav.{}.processing", std::process::id()));
    let mut created = false;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        created = true;
        let mut file = BufWriter::with_capacity(256 * 1024, file);
        file.write_all(&header(bytes as u32))?;
        let mut processor = VoiceProcessor::with_backend(mode, backend)?;
        let mut remaining = mic.frames;
        let mut written = 0u64;
        let mut limiter_gain = 1.0f32;
        let mut emit = |mut output: Vec<StereoFrame>| -> Result<()> {
            if let Some(system) = system.as_mut() {
                let original = system.read(output.len())?;
                for (frame, original) in output.iter_mut().zip(original) {
                    for ch in 0..2 {
                        frame[ch] += original[ch];
                    }
                }
                // Same peak-safe block limiter as the recording mixer: retain
                // stereo balance instead of hard-clipping overlapping sources.
                for block in output.chunks_mut(960) {
                    let peak = block
                        .iter()
                        .flatten()
                        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
                    let target = if peak > 0.98 { 0.98 / peak } else { 1.0 };
                    limiter_gain = limiter_gain.min(target);
                    for frame in block {
                        for sample in frame {
                            *sample *= limiter_gain;
                        }
                    }
                    limiter_gain = (limiter_gain + 0.02).min(1.0);
                }
            }
            written += output.len() as u64;
            progress.store(written.saturating_mul(1000)/total_frames.max(1),Ordering::Release);
            write_frames(&mut file, &output)
        };
        while remaining > 0 {
            ensure!(!cancel.load(Ordering::Acquire),"Voice enhancement canceled");
            let count = remaining.min(4800) as usize;
            emit(processor.process(&mic.read(count)?)?)?;
            remaining -= count as u64;
        }
        emit(processor.finish()?)?;
        ensure!(!cancel.load(Ordering::Acquire),"Voice enhancement canceled");
        ensure!(written == mic.frames, "Processed audio duration mismatch");
        file.flush()?;
        file.get_ref().sync_all()?;
        drop(file);
        std::fs::rename(&temporary, destination)?;
        Ok(())
    }))
    .unwrap_or_else(|_| {
        Err(anyhow::anyhow!(
            "Noise suppression stopped unexpectedly; original audio is preserved"
        ))
    });
    if result.is_err() && created {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn off_sample_is_exact_and_cancellation_is_observed() {
        let frames = vec![[0.2, 0.3]; 1201];
        assert_eq!(
            process_microphone_sample(
                &frames,
                VoiceProcessing::Off,
                NoiseSuppression::DeepFilterNet3,
                &AtomicBool::new(false)
            )
            .unwrap(),
            frames
        );
        assert!(
            process_microphone_sample(
                &frames,
                VoiceProcessing::Off,
                NoiseSuppression::Rnnoise,
                &AtomicBool::new(true)
            )
            .is_err()
        );
        assert_eq!(
            microphone_sample_wav(&frames).unwrap().len(),
            44 + frames.len() * 8
        );
    }
    #[test]
    fn both_backends_preserve_partial_samples_without_realtime_fallback() {
        for backend in [NoiseSuppression::Rnnoise, NoiseSuppression::DeepFilterNet3] {
            for count in [0, 1, 137, 479, 480, 481, 4801] {
                let frames = vec![[0.02; 2]; count];
                let output = process_microphone_sample(
                    &frames,
                    VoiceProcessing::Standard,
                    backend,
                    &AtomicBool::new(false),
                )
                .unwrap();
                assert_eq!(output.len(), count);
                assert!(output.iter().flatten().all(|value| value.is_finite()));
                assert_eq!(
                    process_microphone_sample(
                        &frames,
                        VoiceProcessing::Off,
                        backend,
                        &AtomicBool::new(false)
                    )
                    .unwrap(),
                    frames
                );
            }
        }
    }
    #[test]
    fn rejects_bad_sources_without_leaving_derived_files() {
        let root = std::env::temp_dir().join(format!(
            "kelios-invalid-audio-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("raw.wav");
        let output = root.join("clean.wav");
        std::fs::write(&source, b"incomplete audio").unwrap();
        assert!(
            process_recorded_microphone(
                &source,
                &output,
                None,
                VoiceProcessing::Standard,
                NoiseSuppression::Rnnoise
            )
            .is_err()
        );
        assert!(!output.exists());
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_file(source).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn file_processing_preserves_raw_stems_and_duration() {
        let root = std::env::temp_dir().join(format!(
            "kelios-offline-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("raw.wav");
        let system = root.join("system.wav");
        let out = root.join("clean.wav");
        let raw = microphone_sample_wav(&vec![[0.1; 2]; 5281]).unwrap();
        let music = microphone_sample_wav(&vec![[0.15, -0.15]; 5281]).unwrap();
        std::fs::write(&source, &raw).unwrap();
        std::fs::write(&system, &music).unwrap();
        process_recorded_microphone(
            &source,
            &out,
            Some(&system),
            VoiceProcessing::Standard,
            NoiseSuppression::DeepFilterNet3,
        )
        .unwrap();
        assert_eq!(std::fs::read(&source).unwrap(), raw);
        assert_eq!(std::fs::read(&system).unwrap(), music);
        assert_eq!(Stem::open(&out).unwrap().frames, 5281);
        assert!(
            process_recorded_microphone(
                &source,
                &out,
                None,
                VoiceProcessing::Off,
                NoiseSuppression::Rnnoise
            )
            .is_err()
        );
        for path in [&source, &system, &out] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(root).unwrap();
    }
}
