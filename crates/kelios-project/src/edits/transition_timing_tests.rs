use super::*;

fn fixture(seconds: f64) -> ProjectManifest {
    let mut project = ProjectManifest::new("continuous-transitions", seconds, 30);
    for kind in [
        TrackKind::Screen,
        TrackKind::Microphone,
        TrackKind::SystemAudio,
        TrackKind::Camera,
        TrackKind::Annotations,
    ] {
        project.add_recording_track(
            kind,
            format!(
                "{}.{}",
                kind.stable_name(),
                if matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio) {
                    "wav"
                } else if kind == TrackKind::Annotations {
                    "json"
                } else {
                    "mp4"
                }
            ),
        );
    }
    project
}
fn add(project: &mut ProjectManifest, id: &str, kind: AssetKind, element: bool) {
    project.assets.push(ProjectAsset {
        id: id.into(),
        kind,
        display_name: Some(id.into()),
        is_element: element,
        generated: false,
        relative_path: format!(
            "{id}.{}",
            if kind == AssetKind::Audio {
                "wav"
            } else if kind == AssetKind::Video {
                "mp4"
            } else {
                "png"
            }
        ),
        duration_ticks: project.duration_ticks,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: id.into(),
            timeline_start_ticks: 0,
            as_element: element,
        })
        .unwrap();
}
fn transition(kind: TransitionKind, inserted: bool) -> ClipTransition {
    ClipTransition {
        kind,
        duration_ticks: 800_000,
        speed_base_duration_ticks: Some(800_000),
        inserted,
    }
}
fn set(project: &mut ProjectManifest, effect: Option<ClipTransition>) {
    project
        .apply_edit(EditOperation::SetTransitions {
            scope: TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition: effect,
        })
        .unwrap();
}
fn clip_times(project: &ProjectManifest) -> Vec<(String, u64, u64, u64, u64)> {
    project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .map(|clip| {
            (
                clip.id.clone(),
                clip.timeline_start_ticks,
                clip.duration_ticks,
                clip.source_start_ticks,
                clip.source_duration_ticks(),
            )
        })
        .collect()
}

#[test]
fn ten_cuts_with_different_effects_keep_total_time_every_lane_and_sources_unchanged() {
    let mut project = fixture(22.0);
    add(&mut project, "music", AssetKind::Audio, false);
    add(&mut project, "overlay", AssetKind::Video, false);
    add(&mut project, "photo", AssetKind::Image, false);
    add(&mut project, "shape-text", AssetKind::Image, true);
    for cut in (1..=10).rev() {
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: cut * 2_000_000,
            })
            .unwrap();
    }
    let before = project.clone();
    let times = clip_times(&project);
    let ids = project.tracks[0]
        .clips
        .iter()
        .take(10)
        .map(|clip| clip.id.clone())
        .collect::<Vec<_>>();
    for (index, id) in ids.into_iter().enumerate() {
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: id,
                transition: Some(transition(TransitionKind::ALL[index], false)),
            })
            .unwrap();
        assert_eq!(project.duration_ticks, 22_000_000);
        assert_eq!(clip_times(&project), times);
        assert_eq!(project.assets, before.assets);
        assert_eq!(project.tracks[1..], before.tracks[1..]);
    }
    assert_eq!(
        decode_manifest(&encode_manifest(&project).unwrap(), "continuous").unwrap(),
        project
    );
    set(&mut project, None);
    assert_eq!(project, before);
}

#[test]
fn schema22_holds_upgrade_once_without_touching_independent_layers_or_source_ranges() {
    let mut project = fixture(12.0);
    for at in [8_000_000, 4_000_000] {
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: at,
            })
            .unwrap();
    }
    for (id, kind, element) in [
        ("music", AssetKind::Audio, false),
        ("overlay", AssetKind::Video, false),
        ("image", AssetKind::Image, false),
        ("shape", AssetKind::Image, true),
    ] {
        add(&mut project, id, kind, element);
    }
    project.transcripts.push(TranscriptTrack {
        id: "captions".into(),
        language: "en".into(),
        source_track_id: None,
        segments: vec![TranscriptSegment {
            id: "linked".into(),
            start_ticks: 9_000_000,
            end_ticks: 10_000_000,
            linked_media: true,
            words: vec![TranscriptWord {
                id: "word".into(),
                text: "Kept".into(),
                start_ticks: 9_200_000,
                end_ticks: 9_800_000,
            }],
        }],
    });
    let base = project.clone();
    set(
        &mut project,
        Some(transition(TransitionKind::SwipeLeft, true)),
    );
    // Manual captions added later, including inside a hold, are independent.
    project.transcripts[0].segments.insert(
        0,
        TranscriptSegment {
            id: "manual".into(),
            start_ticks: 4_200_000,
            end_ticks: 4_500_000,
            linked_media: false,
            words: vec![TranscriptWord {
                id: "manual-word".into(),
                text: "Independent".into(),
                start_ticks: 4_200_000,
                end_ticks: 4_500_000,
            }],
        },
    );
    let manual = project.transcripts[0].segments[0].clone();
    let independent = project
        .tracks
        .iter()
        .filter(|track| !transitions::follows_video_transition(track.kind))
        .cloned()
        .collect::<Vec<_>>();
    project.schema_version = 22;
    let bytes = encode_manifest(&project).unwrap();
    let original = bytes.clone();
    let converted = decode_manifest(&bytes, "continuous").unwrap();
    assert_eq!(bytes, original, "Decoding never writes the old manifest");
    assert_eq!(converted.schema_version, CURRENT_SCHEMA_VERSION);
    assert_eq!(converted.duration_ticks, 12_000_000);
    assert_eq!(converted.assets, base.assets);
    assert_eq!(
        converted
            .tracks
            .iter()
            .filter(|track| !transitions::follows_video_transition(track.kind))
            .cloned()
            .collect::<Vec<_>>(),
        independent
    );
    assert_eq!(
        converted.transcripts[0].segments[1],
        base.transcripts[0].segments[0]
    );
    assert_eq!(converted.transcripts[0].segments[0], manual);
    assert!(
        converted.tracks[0]
            .clips
            .iter()
            .all(|clip| clip.transition_out.is_none_or(|effect| !effect.inserted))
    );
    for (clip, original) in converted.tracks[0].clips.iter().zip(&base.tracks[0].clips) {
        assert_eq!(
            (
                clip.timeline_start_ticks,
                clip.duration_ticks,
                clip.source_start_ticks,
                clip.source_duration_ticks()
            ),
            (
                original.timeline_start_ticks,
                original.duration_ticks,
                original.source_start_ticks,
                original.source_duration_ticks()
            )
        );
    }
    assert_eq!(
        decode_manifest(&encode_manifest(&converted).unwrap(), "continuous").unwrap(),
        converted
    );
}

#[test]
fn old_tiny_holds_remove_only_the_marked_gap_and_invalid_layouts_fail_closed() {
    let mut project = fixture(0.04);
    project
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 20_000,
        })
        .unwrap();
    set(&mut project, Some(transition(TransitionKind::Fade, true)));
    project.schema_version = 22;
    let bytes = encode_manifest(&project).unwrap();
    let converted = decode_manifest(&bytes, "tiny").unwrap();
    assert_eq!(converted.duration_ticks, 40_000);
    assert!(
        converted.tracks[0].clips[0].transition_out.is_none(),
        "Too-short neighbors fall back to a cut, not a frozen interval"
    );
    project.tracks[0].clips[1].timeline_start_ticks += 100_000;
    assert!(
        decode_manifest(&encode_manifest(&project).unwrap(), "invalid").is_err(),
        "Never guess away an unrecognized gap"
    );
}

#[test]
fn ordinary_gaps_and_existing_centered_effects_are_not_migrated_or_retimed() {
    let mut project = fixture(12.0);
    project
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 4_000_000,
        })
        .unwrap();
    set(&mut project, Some(transition(TransitionKind::Fade, false)));
    let before = project.clone();
    project.schema_version = 22;
    assert_eq!(
        decode_manifest(&encode_manifest(&project).unwrap(), "continuous").unwrap(),
        before
    );
    project.tracks[0].clips[0].transition_out = None;
    project.tracks[0].clips[1].timeline_start_ticks += 1_000_000;
    project.duration_ticks += 1_000_000;
    let mut expected = project.clone();
    expected.schema_version = CURRENT_SCHEMA_VERSION;
    assert_eq!(
        decode_manifest(&encode_manifest(&project).unwrap(), "gap").unwrap(),
        expected
    );
}

#[test]
fn converting_marked_holds_preserves_unrelated_empty_tail_time() {
    let mut project=fixture(12.0);
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:6_000_000}).unwrap();
    set(&mut project,Some(transition(TransitionKind::Fade,true)));
    project.duration_ticks+=2_000_000;
    project.schema_version=22;
    let converted=decode_manifest(&encode_manifest(&project).unwrap(),"tail").unwrap();
    assert_eq!(converted.duration_ticks,14_000_000,"Close the marked 0.8s hold, not unrelated empty time");
}
