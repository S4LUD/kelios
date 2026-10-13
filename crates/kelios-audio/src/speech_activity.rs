//! Conservative offline quiet/speech assessment using the bundled RNNoise VAD
//! plus an independent amplitude check. Results are suggestions, never cuts.
use anyhow::{Result, ensure};
use std::sync::atomic::{AtomicBool, Ordering};
pub fn quiet_voice_ranges(wav: &[u8], cancel: &AtomicBool) -> Result<Vec<(f64, f64)>> {
    ensure!(
        wav.len() > 44
            && &wav[..4] == b"RIFF"
            && &wav[8..16] == b"WAVEfmt "
            && &wav[36..40] == b"data",
        "Unsupported speech-analysis WAV"
    );
    ensure!(
        u16::from_le_bytes(wav[20..22].try_into()?) == 1
            && u16::from_le_bytes(wav[22..24].try_into()?) == 1
            && u32::from_le_bytes(wav[24..28].try_into()?) == 16000
            && u16::from_le_bytes(wav[34..36].try_into()?) == 16,
        "Speech analysis requires mono PCM16 at 16kHz"
    );
    ensure!((wav.len() - 44) % 2 == 0, "Incomplete speech-analysis WAV");
    let mut model = nnnoiseless::DenoiseState::new();
    let mut output = vec![0.; 480];
    let mut input = vec![0.; 480];
    let mut ranges = Vec::new();
    let mut start = None;
    let mut elapsed = 0.;
    for bytes in wav[44..].chunks(320) {
        ensure!(!cancel.load(Ordering::Acquire), "Speech analysis canceled");
        let samples = bytes
            .chunks_exact(2)
            .map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])))
            .collect::<Vec<_>>();
        if samples.len() < 160 {
            break;
        }
        let rms = (samples
            .iter()
            .map(|s| (f64::from(*s) / 32768.).powi(2))
            .sum::<f64>()
            / samples.len() as f64)
            .sqrt();
        for (i, value) in input.iter_mut().enumerate() {
            let a = i / 3;
            let b = (a + 1).min(samples.len() - 1);
            *value = samples[a] + (samples[b] - samples[a]) * (i % 3) as f32 / 3.;
        }
        let probability = model.process_frame(&mut output, &input);
        let quiet = elapsed >= 0.2 && probability.is_finite() && probability < 0.15 && rms < 0.005;
        if quiet {
            start.get_or_insert(elapsed);
        } else if let Some(a) = start.take() {
            if elapsed - a >= 1.4 {
                ranges.push((a + 0.2, elapsed - 0.2));
            }
        }
        elapsed += 0.01;
    }
    if let Some(a) = start {
        if elapsed - a >= 1.4 {
            ranges.push((a + 0.2, elapsed - 0.2));
        }
    }
    Ok(ranges)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn wav(samples: Vec<i16>) -> Vec<u8> {
        let mut b = Vec::new();
        let size = samples.len() as u32 * 2;
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(size + 36).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&16000u32.to_le_bytes());
        b.extend_from_slice(&32000u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&size.to_le_bytes());
        for s in samples {
            b.extend_from_slice(&s.to_le_bytes());
        }
        b
    }
    #[test]
    fn quiet_requires_both_vad_and_low_amplitude_and_preserves_margins() {
        let quiet = wav(vec![0; 48000]);
        let ranges = quiet_voice_ranges(&quiet, &AtomicBool::new(false)).unwrap();
        assert_eq!(ranges.len(), 1);
        assert!(ranges[0].0 >= 0.39 && ranges[0].1 <= 2.81);
        let loud = wav((0..48000)
            .map(|i| ((i as f64 * 0.17).sin() * 10000.) as i16)
            .collect());
        assert!(
            quiet_voice_ranges(&loud, &AtomicBool::new(false))
                .unwrap()
                .is_empty()
        );
        assert!(quiet_voice_ranges(&quiet, &AtomicBool::new(true)).is_err());
        assert!(quiet_voice_ranges(b"bad wav", &AtomicBool::new(false)).is_err());
    }
}
