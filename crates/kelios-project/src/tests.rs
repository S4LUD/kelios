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
fn upgrades_placed_element_assets_out_of_the_media_library() {
    let mut project = ProjectManifest::new("recording-1", 2.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-shape"),
        kind: AssetKind::Image,
        display_name: Some(String::from("Rectangle")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/element-rectangle.png"),
        duration_ticks: 2_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: String::from("asset-shape"),
            timeline_start_ticks: 0,
            as_element: true,
        })
        .unwrap();

    let mut encoded = serde_json::to_value(project).unwrap();
    encoded["schema_version"] = serde_json::Value::from(10);
    encoded
        .as_object_mut()
        .unwrap()
        .remove("recording_source_asset_id");
    encoded["assets"][1]
        .as_object_mut()
        .unwrap()
        .remove("is_element");
    encoded["assets"][1]
        .as_object_mut()
        .unwrap()
        .remove("generated");
    let decoded = decode_manifest(&serde_json::to_vec(&encoded).unwrap(), "unused").unwrap();

    assert_eq!(decoded.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(
        decoded.recording_source_asset_id.as_deref(),
        Some("asset-screen")
    );
    assert!(decoded.assets[1].is_element);
    assert!(decoded.assets[1].generated);

    encoded["schema_version"] = serde_json::Value::from(CURRENT_SCHEMA_VERSION);
    encoded["assets"][1]["is_element"] = serde_json::Value::Bool(false);
    encoded["assets"][1]["generated"] = serde_json::Value::Bool(false);
    let normalized = decode_manifest(&serde_json::to_vec(&encoded).unwrap(), "unused").unwrap();
    assert!(normalized.assets[1].is_element);
    assert!(normalized.assets[1].generated);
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

fn add_test_transcript(project: &mut ProjectManifest) {
    project.transcripts.push(TranscriptTrack {
        id: String::from("transcript-source"),
        language: String::from("en"),
        source_track_id: Some(String::from("track-microphone")),
        segments: vec![TranscriptSegment {
            id: String::from("sentence-1"),
            start_ticks: 1_000_000,
            end_ticks: 3_000_000,
            words: vec![
                TranscriptWord {
                    id: String::from("word-1"),
                    text: String::from("hello"),
                    start_ticks: 1_000_000,
                    end_ticks: 2_000_000,
                },
                TranscriptWord {
                    id: String::from("word-2"),
                    text: String::from("world"),
                    start_ticks: 2_000_000,
                    end_ticks: 3_000_000,
                },
            ],
        }],
    });
}

#[test]
fn transcript_corrections_preserve_the_linked_sentence_time() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    add_test_transcript(&mut project);

    project
        .apply_edit(EditOperation::SetTranscriptSegmentText {
            transcript_id: String::from("transcript-source"),
            segment_id: String::from("sentence-1"),
            text: String::from("hello beautiful world"),
        })
        .unwrap();

    let segment = &project.transcripts[0].segments[0];
    assert_eq!(segment.text(), "hello beautiful world");
    assert_eq!(segment.start_ticks, 1_000_000);
    assert_eq!(segment.end_ticks, 3_000_000);
    assert!(project.validate().is_ok());

    let middle_id = project.transcripts[0].segments[0].words[1].id.clone();
    project
        .apply_edit(EditOperation::SetTranscriptWordText {
            transcript_id: String::from("transcript-source"),
            word_id: middle_id,
            text: String::from("wonderful"),
        })
        .unwrap();
    assert_eq!(
        project.transcripts[0].segments[0].text(),
        "hello wonderful world"
    );
}

#[test]
fn deleting_a_transcript_word_ripple_edits_every_media_track() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    add_test_transcript(&mut project);

    project
        .apply_edit(EditOperation::DeleteTranscriptWords {
            transcript_id: String::from("transcript-source"),
            word_ids: vec![String::from("word-1")],
        })
        .unwrap();

    assert_eq!(project.duration_ticks, 3_000_000);
    for track in &project.tracks {
        assert_eq!(track.clips.len(), 2);
        assert_eq!(track.clips[0].duration_ticks, 1_000_000);
        assert_eq!(track.clips[1].timeline_start_ticks, 1_000_000);
        assert_eq!(track.clips[1].source_start_ticks, 2_000_000);
        assert_eq!(track.clips[1].duration_ticks, 2_000_000);
    }
    let remaining = &project.transcripts[0].segments[0].words[0];
    assert_eq!(remaining.text, "world");
    assert_eq!(remaining.start_ticks, 1_000_000);
    assert_eq!(remaining.end_ticks, 2_000_000);
    assert!(project.validate().is_ok());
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

#[test]
fn imported_media_is_placed_on_a_non_ripple_overlay_track() {
    let mut project = ProjectManifest::new("recording-1", 10.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-import-image"),
        kind: AssetKind::Image,
        display_name: Some(String::from("title.png")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/title.png"),
        duration_ticks: 5_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: String::from("asset-import-image"),
            timeline_start_ticks: 8_000_000,
            as_element: false,
        })
        .unwrap();

    let track = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Media)
        .unwrap();
    assert_eq!(track.clips[0].timeline_start_ticks, 8_000_000);
    assert_eq!(track.clips[0].duration_ticks, 2_000_000);
    project
        .apply_edit(EditOperation::Move {
            clip_id: track.clips[0].id.clone(),
            delta_ticks: -1_000_000,
        })
        .unwrap();
    let moved = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Media)
        .unwrap();
    assert_eq!(moved.clips[0].timeline_start_ticks, 7_000_000);
}

#[test]
fn imported_media_can_be_appended_to_the_primary_video_track() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-slide"),
        kind: AssetKind::Image,
        display_name: Some(String::from("slide.png")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/slide.png"),
        duration_ticks: 5_000_000,
        waveform: None,
    });

    project
        .apply_edit(EditOperation::AppendAssetToVideoTrack {
            asset_id: String::from("asset-slide"),
        })
        .unwrap();

    let screen = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .unwrap();
    assert_eq!(screen.clips.len(), 2);
    assert_eq!(screen.clips[1].asset_id, "asset-slide");
    assert_eq!(screen.clips[1].timeline_start_ticks, 4_000_000);
    assert_eq!(project.duration_ticks, 9_000_000);
    assert!(project.validate().is_ok());
}

#[test]
fn imported_primary_media_does_not_inherit_recording_metadata() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.interactions.push(InteractionEvent {
        at_ticks: 1_000_000,
        kind: InteractionKind::CursorMove,
        x: 2_500,
        y: 7_500,
        cursor: CursorAppearance::Arrow,
    });
    project.assets.push(ProjectAsset {
        id: String::from("asset-slide"),
        kind: AssetKind::Image,
        display_name: Some(String::from("slide.png")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/slide.png"),
        duration_ticks: 2_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AppendAssetToVideoTrack {
            asset_id: String::from("asset-slide"),
        })
        .unwrap();

    assert_eq!(
        project
            .recording_source_time_at(1_500_000)
            .unwrap()
            .source_ticks,
        1_500_000
    );
    assert!(project.recording_source_time_at(4_500_000).is_none());
    assert!(
        project
            .timeline_recording_interactions()
            .contains(&project.interactions[0])
    );
}

#[test]
fn reordered_recording_clips_project_metadata_and_sidecars_by_source_time() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Camera, "camera.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    project.interactions.push(InteractionEvent {
        at_ticks: 1_000_000,
        kind: InteractionKind::Click,
        x: 5_000,
        y: 5_000,
        cursor: CursorAppearance::Hand,
    });
    project.assets.push(ProjectAsset {
        id: String::from("asset-intro"),
        kind: AssetKind::Image,
        display_name: Some(String::from("intro.png")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/intro.png"),
        duration_ticks: 2_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AppendAssetToVideoTrack {
            asset_id: String::from("asset-intro"),
        })
        .unwrap();
    let imported_clip = project.tracks[0].clips[1].id.clone();
    project
        .apply_edit(EditOperation::Move {
            clip_id: imported_clip,
            delta_ticks: -4_000_000,
        })
        .unwrap();

    assert!(project.recording_source_time_at(1_000_000).is_none());
    assert_eq!(
        project
            .recording_source_time_at(3_000_000)
            .unwrap()
            .source_ticks,
        1_000_000
    );
    assert_eq!(
        project.timeline_recording_interactions()[0].at_ticks,
        3_000_000
    );
    for track in project
        .tracks
        .iter()
        .filter(|track| matches!(track.kind, TrackKind::Camera | TrackKind::Microphone))
    {
        assert_eq!(track.clips.len(), 1);
        assert_eq!(track.clips[0].timeline_start_ticks, 2_000_000);
        assert_eq!(track.clips[0].source_start_ticks, 0);
        assert_eq!(track.clips[0].duration_ticks, 4_000_000);
    }
    assert!(project.validate().is_ok());
}

#[test]
fn deleting_a_recording_range_keeps_sidecars_on_the_same_source_range() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::SystemAudio, "system.wav");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    let first = project.tracks[0].clips[0].id.clone();
    project
        .apply_edit(EditOperation::DeleteClip { clip_id: first })
        .unwrap();

    let screen = &project.tracks[0].clips[0];
    let audio = &project.tracks[1].clips[0];
    assert_eq!(screen.timeline_start_ticks, 0);
    assert_eq!(screen.source_start_ticks, 1_000_000);
    assert_eq!(audio.timeline_start_ticks, screen.timeline_start_ticks);
    assert_eq!(audio.source_start_ticks, screen.source_start_ticks);
    assert_eq!(audio.duration_ticks, screen.duration_ticks);
    assert!(project.validate().is_ok());
}

#[test]
fn imported_audio_supports_bounded_volume_and_fades() {
    let mut project = ProjectManifest::new("recording-1", 10.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-import-audio"),
        kind: AssetKind::Audio,
        display_name: Some(String::from("music.wav")),
        is_element: false,
        generated: false,
        relative_path: String::from("assets/imports/music.wav"),
        duration_ticks: 6_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: String::from("asset-import-audio"),
            timeline_start_ticks: 1_000_000,
            as_element: false,
        })
        .unwrap();
    let clip_id = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Audio)
        .unwrap()
        .clips[0]
        .id
        .clone();
    project
        .apply_edit(EditOperation::SetAudio {
            clip_id: clip_id.clone(),
            gain_milli: 750,
            muted: false,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetAudioFades {
            clip_id,
            fade_in_ticks: 1_000_000,
            fade_out_ticks: 2_000_000,
        })
        .unwrap();
    let clip = &project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Audio)
        .unwrap()
        .clips[0];
    assert_eq!(clip.audio.gain_milli, 750);
    assert_eq!(clip.audio.fade_in_ticks, 1_000_000);
    assert_eq!(clip.audio.fade_out_ticks, 2_000_000);
    assert!(project.validate().is_ok());
}

#[test]
fn transitions_are_bound_to_valid_screen_clip_boundaries() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTransition {
            clip_id: String::from("clip-screen"),
            transition: Some(ClipTransition {
                kind: TransitionKind::Fade,
                duration_ticks: 400_000,
            }),
        })
        .unwrap();
    assert_eq!(
        project.tracks[0].clips[0]
            .transition_out
            .unwrap()
            .duration_ticks,
        400_000
    );

    let last_id = project.tracks[0].clips[1].id.clone();
    project
        .apply_edit(EditOperation::DeleteClip { clip_id: last_id })
        .unwrap();
    assert!(project.tracks[0].clips[0].transition_out.is_none());
}

#[test]
fn image_elements_store_position_rotation_and_animation() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-star"),
        kind: AssetKind::Image,
        display_name: Some(String::from("Star")),
        is_element: true,
        generated: true,
        relative_path: String::from("assets/imports/star.png"),
        duration_ticks: 2_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: String::from("asset-star"),
            timeline_start_ticks: 1_000_000,
            as_element: true,
        })
        .unwrap();
    let clip_id = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0]
        .id
        .clone();
    project
        .apply_edit(EditOperation::SetElementVisual {
            clip_id,
            position_x_milli: 250,
            position_y_milli: -300,
            scale_milli: 750,
            opacity_milli: 850,
            rotation_milli_degrees: 25_000,
            entrance_animation: ElementAnimation::Scale,
            exit_animation: ElementAnimation::Fade,
            animation_duration_ticks: 300_000,
        })
        .unwrap();
    let visual = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0]
        .visual;
    assert_eq!(visual.position_x_milli, 250);
    assert_eq!(visual.rotation_milli_degrees, 25_000);
    assert_eq!(visual.entrance_animation, ElementAnimation::Scale);
    assert!(project.validate().is_ok());
}

#[test]
fn image_elements_move_freely_and_can_extend_to_the_project_bounds() {
    let mut project = ProjectManifest::new("element-range", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("asset-element"),
        kind: AssetKind::Image,
        display_name: Some(String::from("Element")),
        is_element: true,
        generated: true,
        relative_path: String::from("assets/imports/element.png"),
        duration_ticks: 2_000_000,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: String::from("asset-element"),
            timeline_start_ticks: 0,
            as_element: true,
        })
        .unwrap();
    let clip_id = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0]
        .id
        .clone();

    project
        .apply_edit(EditOperation::Move {
            clip_id: clip_id.clone(),
            delta_ticks: 1_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::TrimEnd {
            clip_id: clip_id.clone(),
            delta_ticks: -1_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::TrimStart {
            clip_id,
            delta_ticks: -1_000_000,
        })
        .unwrap();

    let clip = &project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0];
    assert_eq!(clip.timeline_start_ticks, 0);
    assert_eq!(clip.source_start_ticks, 0);
    assert_eq!(clip.duration_ticks, 4_000_000);
    assert!(project.validate().is_ok());
}
