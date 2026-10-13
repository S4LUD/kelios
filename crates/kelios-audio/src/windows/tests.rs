use super::*;

#[test]
fn shared_level_has_fast_attack_and_bounded_decay() {
    let level = shared_level();
    assert_eq!(load_level(&level), 0.0);
    update_level(&level, 0.8);
    assert!((0.7..=0.8).contains(&load_level(&level)));
    update_level(&level, 0.0);
    let decayed = load_level(&level);
    assert!(decayed > 0.0 && decayed < 0.8);
    update_level(&level, f32::NAN);
    assert!(load_level(&level).is_finite());
}

#[test]
fn shared_level_reaches_exact_zero_without_more_audio_packets() {
    assert_eq!(decayed_level(1.0, 1_000), 0.0);
}

fn sine_i16_stereo(rate: u32, secs: f32, amp: f32) -> Vec<u8> {
    let n = (rate as f32 * secs) as usize;
    let mut raw = Vec::with_capacity(n * 4);
    for i in 0..n {
        let v = (amp
            * (i as f32 * 440.0 * 2.0 * std::f32::consts::PI / rate as f32).sin()
            * 32767.0) as i16;
        raw.extend_from_slice(&v.to_le_bytes());
        raw.extend_from_slice(&v.to_le_bytes());
    }
    raw
}

#[test]
fn converts_i16_stereo_441_to_mono_48k() {
    let raw = sine_i16_stereo(44100, 0.1, 0.5);
    let out = to_mono_48k(&raw, 2, 44100, SampleType::Int, 16);
    // A streaming resampler retains one boundary frame for interpolation
    // with the next packet.
    assert!((4799..=4800).contains(&out.len()));
    let peak = out.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!(peak > 0.4 && peak <= 0.5, "peak={peak}");
}

#[test]
fn f32_48k_mono_passthrough() {
    let raw: Vec<u8> = [0.25f32, -0.5, 0.0, 1.0]
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    let out = to_mono_48k(&raw, 1, MIX_RATE, SampleType::Float, 32);
    assert_eq!(out, vec![0.25, -0.5, 0.0, 1.0]);
}

#[test]
fn unsupported_layout_yields_silence_gap() {
    assert!(to_mono_48k(&[0u8; 100], 2, 44100, SampleType::Int, 8).is_empty());
    assert!(to_mono_48k(&[], 2, 44100, SampleType::Int, 16).is_empty());
}

#[test]
fn mixer_passes_system_through_without_mic() {
    let mut m = Mixer::new(true, false);
    assert_eq!(m.pop_mixed(100).unwrap(), vec![[0.0; 2]; 100]);
    m.push_sys(&vec![[0.4; 2]; 200]);
    let out = m.pop_mixed(100).unwrap();
    assert_eq!(out, vec![[0.4; 2]; 100]);
    let out = m.pop_mixed(200).unwrap();
    assert_eq!(&out[..100], &vec![[0.4; 2]; 100]);
    assert_eq!(&out[100..], &vec![[0.0; 2]; 100]);
}

#[test]
fn mixer_averages_mic_and_system() {
    let mut m = Mixer::new(true, true);
    m.push_sys(&vec![[0.6; 2]; 100]);
    m.push_mic(&vec![[0.2; 2]; 100]);
    let out = m.pop_mixed(100).unwrap();
    assert!(out.iter().flatten().all(|&v| (v - 0.8).abs() < 1e-6));
}

#[test]
fn mixer_pads_mic_underrun_with_silence() {
    let mut m = Mixer::new(true, true);
    m.push_sys(&vec![[0.6; 2]; 100]);
    m.push_mic(&vec![[0.2; 2]; 40]);
    let out = m.pop_mixed(100).unwrap();
    assert!((out[0][0] - 0.8).abs() < 1e-6);
    // Mic ran dry: system audio keeps its original loudness.
    assert!((out[80][0] - 0.6).abs() < 1e-6);
}

#[test]
fn mixer_caps_queues_against_stall() {
    let mut m = Mixer::new(true, true);
    m.push_sys(&vec![[0.1; 2]; MAX_QUEUED_FRAMES + 1000]);
    let (sys, _) = m.buffered();
    assert_eq!(sys, RECOVERY_QUEUED_FRAMES);
}

#[test]
fn mixer_uses_mic_as_clock_when_system_audio_is_off() {
    let mut m = Mixer::new(false, true);
    m.push_mic(&[[0.35; 2]; 100]);
    assert_eq!(m.pop_mixed(100).unwrap(), vec![[0.35; 2]; 100]);
}

#[test]
fn mixer_exports_synchronized_unmixed_stems() {
    let mut mixer = Mixer::new(true, true);
    mixer.push_sys(&[[0.6, -0.4]; 3]);
    mixer.push_mic(&[[0.2, 0.1]; 1]);
    let (system, mic) = mixer.pop_stems(3).unwrap();
    assert_eq!(system, vec![[0.6, -0.4]; 3]);
    assert_eq!(mic, vec![[0.2, 0.1], [0.0; 2], [0.0; 2]]);
}

#[test]
fn microphone_mute_writes_silence_and_drains_captured_audio() {
    let mut mixer = Mixer::new(false, true);
    mixer.push_mic(&[[0.4; 2]; 4]);
    mixer.set_mic_muted(true);
    assert!(mixer.mic_muted());
    assert_eq!(mixer.pop_mixed(4).unwrap(), vec![[0.0; 2]; 4]);
    assert_eq!(mixer.buffered().1, 0);

    mixer.set_mic_muted(false);
    mixer.push_mic(&[[0.25; 2]; 2]);
    assert_eq!(mixer.pop_mixed(2).unwrap(), vec![[0.25; 2]; 2]);
}

#[test]
fn microphone_can_be_enabled_after_the_mixer_starts() {
    let mut mixer = Mixer::new(false, false);
    assert!(mixer.pop_mixed(2).is_none());

    mixer.set_mic_enabled(true);
    mixer.push_mic(&[[0.25, -0.25]; 2]);
    assert_eq!(
        mixer.pop_mixed(2).unwrap(),
        vec![[0.25, -0.25], [0.25, -0.25]]
    );

    mixer.set_mic_enabled(false);
    mixer.push_mic(&[[0.5; 2]; 2]);
    assert!(mixer.pop_mixed(2).is_none());
}

#[test]
fn system_mute_writes_silence_and_drains_captured_audio() {
    let mut mixer = Mixer::new(true, false);
    mixer.push_sys(&[[0.4; 2]; 4]);
    mixer.set_system_muted(true);
    assert!(mixer.system_muted());
    assert_eq!(mixer.pop_stems(4).unwrap().0, vec![[0.0; 2]; 4]);
    assert_eq!(mixer.buffered().0, 0);
    mixer.set_system_muted(false);
    mixer.push_sys(&[[0.25; 2]; 2]);
    assert_eq!(mixer.pop_mixed(2).unwrap(), vec![[0.25; 2]; 2]);
}

#[test]
fn mixer_applies_input_gain_to_each_stem_and_clamps_samples() {
    let mut mixer = Mixer::new(true, true);
    mixer.set_input_gains(0.5, 2.0);
    mixer.push_sys(&[[0.8, -0.8]]);
    mixer.push_mic(&[[0.75, -0.75]]);

    let (system, mic) = mixer.pop_stems(1).unwrap();
    assert_eq!(system, vec![[0.4, -0.4]]);
    assert_eq!(mic, vec![[1.0, -1.0]]);
}

#[test]
fn system_converter_preserves_stereo() {
    let raw: Vec<u8> = [0.25f32, -0.5, 0.75, -0.25]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    let out = PcmConverter::new(2, MIX_RATE, SampleType::Float, 32, true).convert(&raw);
    assert_eq!(out, vec![[0.25, -0.5], [0.75, -0.25]]);
}

#[test]
fn limiter_prevents_dual_source_clipping() {
    let mut mixer = Mixer::new(true, true);
    mixer.push_sys(&[[1.0; 2]; 960]);
    mixer.push_mic(&[[1.0; 2]; 960]);
    let out = mixer.pop_mixed(960).unwrap();
    let peak = out.iter().flatten().fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!(peak <= 0.981, "peak was {peak}");
}

#[test]
fn disabled_voice_processing_is_sample_exact() {
    let input = vec![[0.25, 0.25], [-0.5, -0.5]];
    assert_eq!(
        VoiceProcessor::new(VoiceProcessing::Off)
            .unwrap()
            .process(&input)
            .unwrap(),
        input
    );
}

#[test]
fn deepfilternet3_buffers_complete_ten_millisecond_frames() {
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let half = vec![[0.01; 2]; nnnoiseless::DenoiseState::FRAME_SIZE / 2];
    assert!(processor.process(&half).unwrap().is_empty());
    let output = processor.process(&half).unwrap();
    assert_eq!(
        output.len() + processor.finish().unwrap().len(),
        nnnoiseless::DenoiseState::FRAME_SIZE
    );
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
    assert!(output.iter().flatten().all(|sample| sample.abs() <= 0.98));
}

#[test]
fn deepfilternet3_flushes_a_partial_final_frame_without_extending_time() {
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let partial = vec![[0.02; 2]; 137];
    assert!(processor.process(&partial).unwrap().is_empty());
    let output = processor.finish().unwrap();
    assert_eq!(output.len(), partial.len());
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
}

#[test]
fn deepfilternet3_stream_preserves_duration_across_irregular_chunks() {
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let total = MIX_RATE as usize * 3 + 137;
    let input = (0..total)
        .map(|index| {
            let sample =
                (index as f32 * 180.0 * 2.0 * std::f32::consts::PI / MIX_RATE as f32).sin() * 0.12;
            [sample, sample]
        })
        .collect::<Vec<_>>();
    let mut output = Vec::with_capacity(total);
    let mut offset = 0;
    for chunk_size in [97usize, 521, 233, 1_009].into_iter().cycle() {
        if offset >= input.len() {
            break;
        }
        let end = (offset + chunk_size).min(input.len());
        output.extend(processor.process(&input[offset..end]).unwrap());
        offset = end;
    }
    output.extend(processor.finish().unwrap());

    assert_eq!(output.len(), input.len());
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
    assert!(output.iter().flatten().all(|sample| sample.abs() <= 0.98));
}

#[test]
fn deepfilternet3_reduces_a_deterministic_stationary_noise_fixture() {
    let mut seed = 0x9e37_79b9u32;
    let input = (0..MIX_RATE as usize * 2)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let normalized = ((seed >> 8) as f32 / 0x00ff_ffff as f32) * 2.0 - 1.0;
            [normalized * 0.035; 2]
        })
        .collect::<Vec<_>>();
    let input_rms =
        (input.iter().map(|frame| frame[0] * frame[0]).sum::<f32>() / input.len() as f32).sqrt();
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let output = processor.process(&input).unwrap();
    let settled = &output[nnnoiseless::DenoiseState::FRAME_SIZE..];
    let output_rms = (settled.iter().map(|frame| frame[0] * frame[0]).sum::<f32>()
        / settled.len() as f32)
        .sqrt();

    assert!(
        output_rms < input_rms * 0.8,
        "stationary noise was not sufficiently reduced ({input_rms} -> {output_rms})"
    );
}

#[test]
fn studio_chain_produces_bounded_finite_audio() {
    let mut processor = VoiceProcessor::new(VoiceProcessing::Studio).unwrap();
    let frame = (0..nnnoiseless::DenoiseState::FRAME_SIZE)
        .map(|index| {
            let sample =
                (index as f32 * 220.0 * 2.0 * std::f32::consts::PI / MIX_RATE as f32).sin() * 0.8;
            [sample, sample]
        })
        .collect::<Vec<_>>();
    let mut output = processor.process(&frame).unwrap();
    output.extend(processor.finish().unwrap());
    assert_eq!(output.len(), frame.len());
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
    assert!(output.iter().flatten().all(|sample| sample.abs() <= 0.98));
}

#[test]
fn deepfilternet3_reset_and_finish_do_not_reuse_the_previous_take() {
    let input = vec![[0.015; 2]; MIX_RATE as usize / 5 + 31];
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let mut first = processor.process(&input).unwrap();
    first.extend(processor.finish().unwrap());
    assert!(processor.finish().unwrap().is_empty());
    processor.reset().unwrap();
    let mut second = processor.process(&input).unwrap();
    second.extend(processor.finish().unwrap());
    assert_eq!(first.len(), input.len());
    assert_eq!(second.len(), input.len());
    for (a, b) in first.iter().zip(&second) {
        assert!((a[0] - b[0]).abs() < 1e-5);
    }
}

#[test]
fn deepfilternet3_sanitizes_nonfinite_input_without_producing_invalid_audio() {
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let input = vec![[f32::NAN, f32::INFINITY]; 777];
    let mut output = processor.process(&input).unwrap();
    output.extend(processor.finish().unwrap());
    assert_eq!(output.len(), input.len());
    assert!(output.iter().flatten().all(|sample| sample.is_finite()));
}

#[test]
#[ignore = "Offline timing measurement; hardware-specific, not a CI performance threshold"]
fn benchmark_offline_deepfilternet3() {
    let started = Instant::now();
    let mut processor = VoiceProcessor::new(VoiceProcessing::Standard).unwrap();
    let startup = started.elapsed();
    let input = (0..MIX_RATE as usize * 5)
        .map(|index| {
            let time = index as f32 / MIX_RATE as f32;
            [0.1 * (2.0 * std::f32::consts::PI * 170.0 * time).sin()
                + 0.03 * (2.0 * std::f32::consts::PI * 913.0 * time).sin(); 2]
        })
        .collect::<Vec<_>>();
    let start = Instant::now();
    let mut count = 0;
    for chunk in input.chunks(960) {
        count += processor.process(chunk).unwrap().len();
    }
    count += processor.finish().unwrap().len();
    assert_eq!(count, input.len());
    eprintln!(
        "DeepFilterNet3: startup={startup:?}, five seconds of audio={:?}, realtime_factor={:.3}",
        start.elapsed(),
        start.elapsed().as_secs_f64() / 5.0
    );
}
