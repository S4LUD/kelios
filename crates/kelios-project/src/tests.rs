use super::*;

#[test]
fn recording_tracks_share_the_project_clock() {
    let mut project = ProjectManifest::new("recording-1", 12.5, 60);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");

    assert_eq!(project.duration_ticks, 12_500_000);
    assert!(project.validate().is_ok());
    assert!(project.tracks.iter().all(|track| {
        track.clips[0].timeline_start_ticks == 0
            && track.clips[0].duration_ticks == project.duration_ticks
    }));
}

#[test]
fn combined_recording_exposes_embedded_audio_as_its_own_lane() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "recording.mp4");
    project.add_embedded_audio_track(
        "recording.mp4",
        Some(AudioWaveform {
            points_per_second: 50,
            peaks: vec![WaveformPeak(-10, 20)],
        }),
    );

    assert!(project.validate().is_ok());
    assert_eq!(project.tracks[1].name, "Mixed audio");
    assert_eq!(
        project.assets[0].relative_path,
        project.assets[1].relative_path
    );
}

#[test]
fn rejects_parent_directory_asset_paths() {
    let mut project = ProjectManifest::new("recording-1", 1.0, 30);
    project.add_recording_track(TrackKind::Screen, "../screen.mp4");
    assert!(matches!(
        project.validate(),
        Err(ProjectValidationError::UnsafeAssetPath(_))
    ));
}

#[test]
fn schema_round_trip_is_stable() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let json = serde_json::to_string(&project).unwrap();
    let decoded: ProjectManifest = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, project);
}

#[test]
fn camera_mask_round_trips_and_applies_only_to_camera_clips() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Camera, "camera.mp4");
    project.set_camera_mask(VisualMask::Circle);

    assert_eq!(project.tracks[0].clips[0].visual.mask, VisualMask::None);
    assert_eq!(project.tracks[1].clips[0].visual.mask, VisualMask::Circle);
    let encoded = serde_json::to_vec(&project).unwrap();
    assert_eq!(decode_manifest(&encoded, "unused").unwrap(), project);
}

#[test]
fn upgrades_version_four_with_rectangular_camera_mask() {
    let version_four = br#"{
        "schema_version": 4,
        "project_id": "recording-1",
        "timebase": {"ticks_per_second": 1000000},
        "duration_ticks": 2000000,
        "frame_rate": {"numerator": 30, "denominator": 1},
        "assets": [{
            "id": "asset-camera", "kind": "video",
            "relative_path": "camera.mp4", "duration_ticks": 2000000
        }],
        "tracks": [{
            "id": "track-camera", "kind": "camera", "name": "Camera",
            "clips": [{
                "id": "clip-camera", "asset_id": "asset-camera",
                "timeline_start_ticks": 0, "source_start_ticks": 0,
                "duration_ticks": 2000000, "visual": {
                    "crop_left": 0, "crop_top": 0, "crop_right": 0,
                    "crop_bottom": 0, "position_x_milli": 0,
                    "position_y_milli": 0, "scale_milli": 1000,
                    "opacity_milli": 1000
                }
            }]
        }]
    }"#;
    let project = decode_manifest(version_four, "unused").unwrap();
    assert_eq!(project.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(project.tracks[0].clips[0].visual.mask, VisualMask::None);
}

#[test]
fn upgrades_version_two_with_default_clip_adjustments() {
    let version_two = br#"{
            "schema_version": 2,
            "project_id": "recording-1",
            "timebase": {"ticks_per_second": 1000000},
            "duration_ticks": 2000000,
            "frame_rate": {"numerator": 30, "denominator": 1},
            "assets": [{
                "id": "asset-screen", "kind": "video",
                "relative_path": "screen.mp4", "duration_ticks": 2000000
            }],
            "tracks": [{
                "id": "track-screen", "kind": "screen", "name": "Screen",
                "clips": [{
                    "id": "clip-screen", "asset_id": "asset-screen",
                    "timeline_start_ticks": 0, "source_start_ticks": 0,
                    "duration_ticks": 2000000
                }]
            }]
        }"#;
    let project = decode_manifest(version_two, "unused").unwrap();
    assert_eq!(project.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        project.tracks[0].clips[0].visual,
        VisualAdjustment::default()
    );
    assert_eq!(project.tracks[0].clips[0].audio, AudioAdjustment::default());
}

#[test]
fn split_preserves_source_timing_and_is_non_destructive() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 1_500_000,
        })
        .unwrap();

    let clips = &project.tracks[0].clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].duration_ticks, 1_500_000);
    assert_eq!(clips[1].timeline_start_ticks, 1_500_000);
    assert_eq!(clips[1].source_start_ticks, 1_500_000);
    assert_eq!(clips[1].duration_ticks, 2_500_000);
    assert_eq!(project.assets.len(), 1);
}

#[test]
fn rejected_edit_leaves_project_unchanged() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let original = project.clone();
    let result = project.apply_edit(EditOperation::TrimStart {
        clip_id: String::from("clip-screen"),
        delta_ticks: 2_000_000,
    });
    assert!(result.is_err());
    assert_eq!(project, original);
}

#[test]
fn stitch_closes_track_gaps_in_timeline_order() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    project.tracks[0].clips[1].timeline_start_ticks = 2_000_000;
    project.tracks[0].clips[1].duration_ticks = 2_000_000;
    project
        .apply_edit(EditOperation::StitchTrack {
            track_id: String::from("track-screen"),
        })
        .unwrap();
    assert_eq!(project.tracks[0].clips[1].timeline_start_ticks, 1_000_000);
}

#[test]
fn moving_visual_clip_reorders_and_packs_the_track() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    let moved_id = project.tracks[0].clips[1].id.clone();

    project
        .apply_edit(EditOperation::Move {
            clip_id: moved_id,
            delta_ticks: -1_000_000,
        })
        .unwrap();

    let clips = &project.tracks[0].clips;
    assert_eq!(clips[0].source_start_ticks, 1_000_000);
    assert_eq!(clips[0].timeline_start_ticks, 0);
    assert_eq!(clips[1].source_start_ticks, 0);
    assert_eq!(clips[1].timeline_start_ticks, 3_000_000);
}

#[test]
fn deleting_visual_clip_closes_the_gap() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    let deleted_id = project.tracks[0].clips[0].id.clone();

    project
        .apply_edit(EditOperation::DeleteClip {
            clip_id: deleted_id,
        })
        .unwrap();

    assert_eq!(project.tracks[0].clips.len(), 1);
    assert_eq!(project.tracks[0].clips[0].timeline_start_ticks, 0);
    assert_eq!(project.tracks[0].clips[0].source_start_ticks, 1_000_000);
}

#[test]
fn audio_clips_can_be_freely_moved_and_deleted() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");

    project
        .apply_edit(EditOperation::TrimEnd {
            clip_id: String::from("clip-microphone"),
            delta_ticks: 1_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::Move {
            clip_id: String::from("clip-microphone"),
            delta_ticks: 500_000,
        })
        .unwrap();
    assert_eq!(project.tracks[0].clips[0].timeline_start_ticks, 500_000);

    project
        .apply_edit(EditOperation::DeleteClip {
            clip_id: String::from("clip-microphone"),
        })
        .unwrap();
    assert!(project.tracks[0].clips.is_empty());
}

#[test]
fn only_visual_clip_can_be_deleted() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");

    project
        .apply_edit(EditOperation::DeleteClip {
            clip_id: String::from("clip-screen"),
        })
        .unwrap();
    assert!(project.tracks[0].clips.is_empty());
}

#[test]
fn visual_and_audio_adjustments_are_typed_and_bounded() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");

    project
        .apply_edit(EditOperation::SetCrop {
            clip_id: String::from("clip-screen"),
            left: 500,
            top: 100,
            right: 500,
            bottom: 100,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetAudio {
            clip_id: String::from("clip-microphone"),
            gain_milli: 1_250,
            muted: true,
        })
        .unwrap();
    assert_eq!(project.tracks[0].clips[0].visual.crop_left, 500);
    assert_eq!(project.tracks[1].clips[0].audio.gain_milli, 1_250);
    assert!(project.tracks[1].clips[0].audio.muted);

    assert!(matches!(
        project.apply_edit(EditOperation::SetAudio {
            clip_id: String::from("clip-screen"),
            gain_milli: 1_000,
            muted: false,
        }),
        Err(ProjectEditError::AdjustmentNotSupported)
    ));
}

#[test]
fn track_mute_does_not_overwrite_clip_mute_settings() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    project
        .apply_edit(EditOperation::SetAudio {
            clip_id: String::from("clip-microphone"),
            gain_milli: 1_250,
            muted: true,
        })
        .unwrap();

    project
        .apply_edit(EditOperation::SetTrackMuted {
            track_id: String::from("track-microphone"),
            muted: true,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTrackMuted {
            track_id: String::from("track-microphone"),
            muted: false,
        })
        .unwrap();

    assert!(!project.tracks[0].muted);
    assert!(project.tracks[0].clips[0].audio.muted);
    assert_eq!(project.tracks[0].clips[0].audio.gain_milli, 1_250);
}

#[test]
fn upgrades_version_one_recording_projects() {
    let legacy = br#"{
            "version": 1,
            "duration_seconds": 3.5,
            "fps": 30,
            "tracks": [
                {"kind": "screen", "file": "screen.mp4"},
                {"kind": "system_audio", "file": "system-audio.wav"}
            ]
        }"#;
    let project = decode_manifest(legacy, "legacy-recording").unwrap();
    assert_eq!(project.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(project.duration_ticks, 3_500_000);
    assert_eq!(project.tracks.len(), 2);
    assert_eq!(project.tracks[1].kind, TrackKind::SystemAudio);
}

#[test]
fn summarizes_float_wav_into_bounded_peaks() {
    let samples = [-1.0f32, -0.5, 0.25, 0.75, -0.2, 0.1, 0.4, 1.0];
    let data_bytes = (samples.len() * 4) as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&3u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&4u32.to_le_bytes());
    wav.extend_from_slice(&32u32.to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(&32u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    let mut cursor = std::io::Cursor::new(wav);
    let waveform = summarize_float_wav(&mut cursor, 2).unwrap();
    assert_eq!(waveform.points_per_second, 2);
    assert_eq!(waveform.peaks.len(), 2);
    assert_eq!(waveform.peaks[0].0, -32767);
    assert!(waveform.peaks[0].1 > 24_000);
    assert!(waveform.peaks[1].1 > 32_000);
}
