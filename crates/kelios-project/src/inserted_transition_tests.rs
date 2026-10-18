use super::*;

fn fixture() -> ProjectManifest {
    let mut p = ProjectManifest::new("inserted", 3.0, 30);
    p.add_recording_track(TrackKind::Screen, "screen.mp4");
    p.add_recording_track(TrackKind::Microphone, "microphone.wav");
    p.apply_edit(EditOperation::Split {
        clip_id: "clip-screen".into(),
        timeline_ticks: 1_000_000,
    })
    .unwrap();
    let right = p.tracks[0].clips[1].id.clone();
    p.apply_edit(EditOperation::Split {
        clip_id: right,
        timeline_ticks: 2_000_000,
    })
    .unwrap();
    p
}
fn set(duration: u64) -> EditOperation {
    EditOperation::SetTransitions {
        scope: TransitionEditScope::AllCuts {
            track_id: "track-screen".into(),
        },
        transition: Some(ClipTransition {
            speed_base_duration_ticks: None,
            kind: TransitionKind::Fade,
            duration_ticks: duration,
            inserted: true,
        }),
    }
}

#[test]
fn whole_track_speed_scales_all_inserted_intervals_without_compounding() {
    let mut p = fixture();
    p.apply_edit(set(1_000_000)).unwrap();
    let assets = p.assets.clone();
    let source_ranges = p.tracks[0]
        .clips
        .iter()
        .map(|c| (c.source_start_ticks, c.source_duration_ticks()))
        .collect::<Vec<_>>();
    for (speed, expected_transition, expected_duration) in [
        (2000, 500_000, 2_500_000),
        (2000, 500_000, 2_500_000),
        (3000, 333_333, 1_666_665),
        (500, 2_000_000, 10_000_000),
        (250, 4_000_000, 20_000_000),
        (1000, 1_000_000, 5_000_000),
    ] {
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: speed,
        })
        .unwrap();
        assert_eq!(p.duration_ticks, expected_duration);
        for pair in p.tracks[0].clips.windows(2) {
            let effect = pair[0].transition_out.unwrap();
            assert_eq!(effect.duration_ticks, expected_transition);
            assert_eq!(effect.speed_base_duration_ticks, Some(1_000_000));
            assert_eq!(
                pair[1].timeline_start_ticks,
                pair[0].timeline_start_ticks + pair[0].duration_ticks + expected_transition
            );
        }
        assert_eq!(p.assets, assets);
        assert_eq!(
            p.tracks[0]
                .clips
                .iter()
                .map(|c| (c.source_start_ticks, c.source_duration_ticks()))
                .collect::<Vec<_>>(),
            source_ranges
        );
        p = decode_manifest(&encode_manifest(&p).unwrap(), "inserted").unwrap();
    }
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    p.apply_edit(EditOperation::SetTransitions {
        scope: TransitionEditScope::AllCuts {
            track_id: "track-screen".into(),
        },
        transition: None,
    })
    .unwrap();
    assert_eq!(
        p.duration_ticks, 1_500_000,
        "Removal closes the effective scaled intervals, not the 1x baselines"
    );
}

#[test]
fn clip_only_speed_preserves_transition_and_failed_track_speed_is_atomic() {
    let mut p = fixture();
    p.apply_edit(set(1_000_000)).unwrap();
    let original = p.tracks[0].clips[0].transition_out;
    p.apply_edit(EditOperation::SetClipSpeed {
        clip_id: "clip-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    assert_eq!(p.tracks[0].clips[0].transition_out, original);
    let before = p.clone();
    assert!(
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 0
        })
        .is_err()
    );
    assert_eq!(p, before);
    // Mixed rates use each outgoing clip's previous speed for the first baseline.
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 1000,
    })
    .unwrap();
    assert_eq!(
        p.tracks[0].clips[0].transition_out.unwrap().duration_ticks,
        2_000_000
    );
    assert_eq!(
        p.tracks[0].clips[1].transition_out.unwrap().duration_ticks,
        1_000_000
    );
}

#[test]
fn whole_track_speed_scales_legacy_overlaps_without_inserting_time() {
    let mut p = fixture();
    p.apply_edit(EditOperation::SetTransition {
        clip_id: "clip-screen".into(),
        transition: Some(ClipTransition {
            kind: TransitionKind::Fade,
            duration_ticks: 400_000,
            inserted: false,
            speed_base_duration_ticks: None,
        }),
    })
    .unwrap();
    for (speed, duration, effect) in [(2000, 1_500_000, 200_000), (1000, 3_000_000, 400_000)] {
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: speed,
        })
        .unwrap();
        assert_eq!(p.duration_ticks, duration);
        assert_eq!(
            p.tracks[0].clips[0].transition_out.unwrap().duration_ticks,
            effect
        );
    }
}

#[test]
fn transition_speed_clamps_are_reversible_and_explicit_duration_resets_baseline() {
    let mut p = fixture();
    p.apply_edit(set(4_000_000)).unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 250,
    })
    .unwrap();
    assert_eq!(
        p.tracks[0].clips[0].transition_out.unwrap().duration_ticks,
        10_000_000
    );
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 1000,
    })
    .unwrap();
    assert_eq!(
        p.tracks[0].clips[0].transition_out.unwrap().duration_ticks,
        4_000_000
    );
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    p.apply_edit(set(1_000_000)).unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 1000,
    })
    .unwrap();
    assert_eq!(
        p.tracks[0].clips[0].transition_out.unwrap().duration_ticks,
        2_000_000
    );
}
#[test]
fn inserted_intervals_add_time_without_consuming_source_and_round_trip() {
    let mut p = fixture();
    let base = p.clone();
    p.apply_edit(set(1_000_000)).unwrap();
    assert_eq!(p.duration_ticks, 5_000_000);
    assert_eq!(p.assets, base.assets);
    assert_eq!(
        p.tracks[0]
            .clips
            .iter()
            .map(|clip| clip.timeline_start_ticks)
            .collect::<Vec<_>>(),
        vec![0, 2_000_000, 4_000_000]
    );
    for (clip, original) in p.tracks[0].clips.iter().zip(&base.tracks[0].clips) {
        assert_eq!(
            (
                clip.duration_ticks,
                clip.source_start_ticks,
                clip.source_duration_ticks()
            ),
            (
                original.duration_ticks,
                original.source_start_ticks,
                original.source_duration_ticks()
            )
        );
    }
    let mic = p
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Microphone)
        .unwrap();
    assert!(
        mic.clips
            .iter()
            .all(|clip| !((clip.timeline_start_ticks < 2_000_000
                && clip.timeline_start_ticks + clip.duration_ticks > 1_000_000)
                || (clip.timeline_start_ticks < 4_000_000
                    && clip.timeline_start_ticks + clip.duration_ticks > 3_000_000)))
    );
    assert_eq!(
        decode_manifest(&encode_manifest(&p).unwrap(), "inserted").unwrap(),
        p
    );
    p.apply_edit(set(2_000_000)).unwrap();
    assert_eq!(p.duration_ticks, 7_000_000);
    p.apply_edit(set(2_000_000)).unwrap();
    assert_eq!(
        p.duration_ticks, 7_000_000,
        "Style reselection must not insert duplicate time"
    );
    p.apply_edit(EditOperation::SetTransitions {
        scope: TransitionEditScope::AllCuts {
            track_id: "track-screen".into(),
        },
        transition: None,
    })
    .unwrap();
    assert_eq!(p.duration_ticks, base.duration_ticks);
    assert_eq!(p.tracks[0].clips, base.tracks[0].clips);
}
#[test]
fn legacy_transition_json_keeps_overlap_semantics() {
    let effect: ClipTransition =
        serde_json::from_str(r#"{"kind":"fade","duration_ticks":300000}"#).unwrap();
    assert!(!effect.inserted);
    assert!(
        serde_json::to_value(effect)
            .unwrap()
            .get("inserted")
            .is_none()
    );
}

#[test]
fn retired_erase_loads_as_overlap_without_changing_saved_timing() {
    let mut p=fixture();
    p.apply_edit(set(1_000_000)).unwrap();
    let mut saved=serde_json::to_value(&p).unwrap();
    saved["tracks"][0]["clips"][0]["transition_out"]["kind"]="erase".into();
    let loaded=decode_manifest(&serde_json::to_vec(&saved).unwrap(),"inserted").unwrap();
    assert_eq!(loaded,p,"Retiring a style must not drop a clip, gap, source range or project timing");
    let encoded=serde_json::to_value(&loaded).unwrap();
    assert_eq!(encoded["tracks"][0]["clips"][0]["transition_out"]["kind"],"fade");
    assert!(TransitionKind::ALL.iter().all(|kind|kind.key()!="erase"));
}
#[test]
fn invalid_inserted_edit_is_atomic() {
    let mut p = fixture();
    let before = p.clone();
    assert!(p.apply_edit(set(0)).is_err());
    assert_eq!(p, before);
    assert!(
        p.apply_edit(EditOperation::SetTransition {
            clip_id: p.tracks[0].clips[2].id.clone(),
            transition: Some(ClipTransition {
                speed_base_duration_ticks: None,
                kind: TransitionKind::Fade,
                duration_ticks: 1_000_000,
                inserted: true
            })
        })
        .is_err()
    );
    assert_eq!(p, before);
}

#[test]
fn inserted_intervals_shift_captions_without_speeding_or_consuming_words() {
    let mut p = fixture();
    p.transcripts.push(TranscriptTrack {
        id: "captions".into(),
        language: "en".into(),
        source_track_id: None,
        segments: vec![TranscriptSegment {
            id: "sentence".into(),
            start_ticks: 2_100_000,
            end_ticks: 2_500_000,
            linked_media: true,
            words: vec![TranscriptWord {
                id: "word".into(),
                text: "Later".into(),
                start_ticks: 2_100_000,
                end_ticks: 2_500_000,
            }],
        }],
    });
    p.apply_edit(set(1_000_000)).unwrap();
    let word = &p.transcripts[0].segments[0].words[0];
    assert_eq!((word.start_ticks, word.end_ticks), (4_100_000, 4_500_000));
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    let word = &p.transcripts[0].segments[0].words[0];
    assert_eq!((word.start_ticks, word.end_ticks), (2_050_000, 2_250_000));
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 1000,
    })
    .unwrap();
    p.apply_edit(EditOperation::SetTransitions {
        scope: TransitionEditScope::AllCuts {
            track_id: "track-screen".into(),
        },
        transition: None,
    })
    .unwrap();
    let word = &p.transcripts[0].segments[0].words[0];
    assert_eq!((word.start_ticks, word.end_ticks), (2_100_000, 2_500_000));
}
