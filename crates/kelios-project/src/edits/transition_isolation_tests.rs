use super::*;

fn fixture() -> ProjectManifest {
    let mut project = ProjectManifest::new("transition-isolation", 12.0, 30);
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
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 4_000_000,
        })
        .unwrap();
    let right = project.tracks[0].clips[1].id.clone();
    project
        .apply_edit(EditOperation::Split {
            clip_id: right,
            timeline_ticks: 8_000_000,
        })
        .unwrap();
    project
}

fn add(
    project: &mut ProjectManifest,
    id: &str,
    kind: AssetKind,
    start: u64,
    duration: u64,
    element: bool,
) {
    project.assets.push(ProjectAsset {
        id: id.into(),
        kind,
        display_name: Some(id.into()),
        is_element: element,
        generated: element,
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
        duration_ticks: duration,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: id.into(),
            timeline_start_ticks: start,
            as_element: element,
        })
        .unwrap();
    let clip = project
        .tracks
        .iter_mut()
        .flat_map(|track| &mut track.clips)
        .find(|clip| clip.asset_id == id)
        .unwrap();
    // Non-default mix/animation/placement values must survive too.
    clip.audio.gain_milli = 700;
    clip.audio.fade_in_ticks = 50_000;
    clip.audio.fade_out_ticks = 75_000;
    if element {
        clip.visual.position_x_milli = 125;
        clip.visual.rotation_milli_degrees = 15_000;
        clip.visual.entrance_animation = ElementAnimation::Fade;
        clip.visual.exit_animation = ElementAnimation::Scale;
        clip.visual.animation_duration_ticks = 100_000;
        project.element_designs.insert(
            id.into(),
            ElementDesign {
                kind: "text".into(),
                text: Some("Independent text".into()),
                font_family: "Arial".into(),
                text_size_percent: 100,
                text_style: Default::default(),
                bounds: None,
            },
        );
    }
}

fn independent(project: &ProjectManifest) -> Vec<ProjectTrack> {
    project
        .tracks
        .iter()
        .filter(|track| !transitions::follows_video_transition(track.kind))
        .cloned()
        .collect()
}

fn effect(duration: u64, kind: TransitionKind, inserted: bool) -> ClipTransition {
    ClipTransition {
        kind,
        duration_ticks: duration,
        inserted,
        speed_base_duration_ticks: None,
    }
}

fn set_all(project: &mut ProjectManifest, transition: Option<ClipTransition>) {
    project
        .apply_edit(EditOperation::SetTransitions {
            scope: TransitionEditScope::AllCuts {
                track_id: "track-screen".into(),
            },
            transition,
        })
        .unwrap();
}

#[test]
fn every_transition_style_leaves_independent_audio_media_and_elements_identical() {
    let mut base = fixture();
    // Before, across, exactly at, and after both cuts; nonzero offsets and trims.
    for (prefix, kind, element) in [
        ("audio", AssetKind::Audio, false),
        ("video", AssetKind::Video, false),
        ("image", AssetKind::Image, false),
        ("shape-text", AssetKind::Image, true),
    ] {
        for (index, start) in [0, 3_500_000, 4_000_000, 7_500_000, 8_000_000, 10_000_000]
            .into_iter()
            .enumerate()
        {
            add(
                &mut base,
                &format!("{prefix}-{index}"),
                kind,
                start,
                1_000_000,
                element,
            );
        }
    }
    let expected = independent(&base);
    let assets = base.assets.clone();
    for kind in TransitionKind::ALL {
        let mut project = base.clone();
        for duration in [500_000, 1_000_000, 250_000] {
            set_all(&mut project, Some(effect(duration, kind, true)));
            assert_eq!(independent(&project), expected, "{kind:?}, {duration}");
            assert_eq!(project.assets, assets);
            assert_eq!(project.element_designs, base.element_designs);
            project = decode_manifest(&encode_manifest(&project).unwrap(), "transition-isolation")
                .unwrap();
            assert_eq!(independent(&project), expected);
        }
        set_all(&mut project, None);
        assert_eq!(independent(&project), expected);
        assert_eq!(project.tracks[0].clips, base.tracks[0].clips);
    }
}

#[test]
fn content_added_inside_a_transition_survives_shrink_and_removal() {
    let mut project = fixture();
    project
        .apply_edit(EditOperation::SetTransition {
            clip_id: "clip-screen".into(),
            transition: Some(effect(1_000_000, TransitionKind::Fade, true)),
        })
        .unwrap();
    for (id, kind, element) in [
        ("music", AssetKind::Audio, false),
        ("overlay", AssetKind::Video, false),
        ("photo", AssetKind::Image, false),
        ("shape", AssetKind::Image, true),
    ] {
        add(&mut project, id, kind, 4_200_000, 500_000, element);
    }
    let expected = independent(&project);
    for transition in [
        Some(effect(500_000, TransitionKind::Fade, true)),
        Some(effect(300_000, TransitionKind::Fade, false)),
        None,
    ] {
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: "clip-screen".into(),
                transition,
            })
            .unwrap();
        assert_eq!(
            independent(&project),
            expected,
            "Content in the hold must not be deleted or shifted"
        );
    }
}

#[test]
fn transition_edits_preserve_long_audio_tail_and_existing_manual_splits() {
    let mut project = fixture();
    add(
        &mut project,
        "music",
        AssetKind::Audio,
        1_000_000,
        20_000_000,
        false,
    );
    let music = project
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.asset_id == "music")
        .unwrap()
        .id
        .clone();
    project
        .apply_edit(EditOperation::Split {
            clip_id: music,
            timeline_ticks: 6_000_000,
        })
        .unwrap();
    let expected = independent(&project);
    for transition in [
        Some(effect(500_000, TransitionKind::Fade, true)),
        Some(effect(1_000_000, TransitionKind::Fade, true)),
        None,
    ] {
        set_all(&mut project, transition);
        assert_eq!(independent(&project), expected);
        assert_eq!(
            project.duration_ticks, 21_000_000,
            "Independent audio tail still owns the project extent"
        );
    }
}

#[test]
fn capture_linked_lanes_still_hold_and_explicit_range_deletion_still_edits_all_lanes() {
    let mut project = fixture();
    add(
        &mut project,
        "music",
        AssetKind::Audio,
        0,
        12_000_000,
        false,
    );
    let independent_before = independent(&project);
    set_all(
        &mut project,
        Some(effect(500_000, TransitionKind::Fade, true)),
    );
    assert_eq!(independent(&project), independent_before);
    for track in project
        .tracks
        .iter()
        .filter(|track| transitions::follows_video_transition(track.kind))
    {
        assert_eq!(
            track.clips.len(),
            3,
            "Capture-linked {:?} follows both holds",
            track.kind
        );
        assert_eq!(track.clips[1].timeline_start_ticks, 4_500_000);
        assert_eq!(track.clips[2].timeline_start_ticks, 9_000_000);
    }
    set_all(&mut project, None);
    project
        .apply_edit(EditOperation::DeleteRange {
            start_ticks: 4_000_000,
            end_ticks: 4_500_000,
        })
        .unwrap();
    assert_ne!(
        independent(&project),
        independent_before,
        "Explicit ripple deletion must retain its existing behavior"
    );
}

#[test]
fn speed_still_applies_to_independent_content_after_transition_isolation() {
    let mut project = fixture();
    add(
        &mut project,
        "music",
        AssetKind::Audio,
        0,
        12_000_000,
        false,
    );
    set_all(
        &mut project,
        Some(effect(500_000, TransitionKind::Fade, true)),
    );
    for rate in [2000, 3000, 500, 1000] {
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: rate,
            })
            .unwrap();
        let clip = &independent(&project)[0].clips[0];
        assert_eq!(clip.speed_milli, rate);
        assert_eq!(clip.source_duration_ticks(), 12_000_000);
        assert_eq!(
            clip.duration_ticks,
            (12_000_000 * 1000 + u64::from(rate) / 2) / u64::from(rate)
        );
    }
}
