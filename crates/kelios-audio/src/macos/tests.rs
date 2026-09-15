use super::*;

#[test]
fn shared_level_reaches_exact_zero_without_more_audio_packets() {
    assert_eq!(decayed_level(1.0, 1_000), 0.0);
}

#[test]
fn resampler_preserves_media_duration() {
    let mut resampler = Resampler::new(44_100, 1);
    let output = resampler.convert(&vec![0.25; 44_100]);
    assert!((output.len() as isize - MIX_RATE as isize).abs() <= 1);
    assert!(output.iter().all(|frame| *frame == [0.25, 0.25]));
}

#[test]
fn mixer_caps_device_clock_backlog() {
    let mut mixer = Mixer::new(true, false);
    mixer.push_sys(&vec![[0.1, -0.1]; MAX_QUEUED_FRAMES + 100]);
    assert_eq!(mixer.buffered().0, RECOVERY_QUEUED_FRAMES);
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
fn voice_processing_off_is_sample_exact() {
    let input = vec![[0.25, 0.25], [-0.5, -0.5]];
    assert_eq!(
        VoiceProcessor::new(VoiceProcessing::Off).process(&input),
        input
    );
}
