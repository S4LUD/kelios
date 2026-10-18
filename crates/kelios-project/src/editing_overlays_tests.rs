use super::*;

fn project() -> ProjectManifest {
    let mut p = ProjectManifest::new("overlays", 6.0, 30);
    p.add_recording_track(TrackKind::Screen, "screen.mp4");
    p.add_recording_track(TrackKind::Camera, "camera.mp4");
    p.add_recording_track(TrackKind::Annotations, "annotations.json");
    p
}
fn zoom() -> ZoomOverride {
    ZoomOverride {
        id: "zoom".into(),
        start_ticks: 2_000_000,
        end_ticks: 4_000_000,
        enter_ticks: 200_000,
        exit_ticks: 200_000,
        scale_milli: 2000,
        focus_x: 2500,
        focus_y: 7500,
    }
}
fn document() -> AnnotationDocument {
    AnnotationDocument {
        version: 1,
        snapshots: vec![
            AnnotationSnapshot {
                at_ticks: 2_000_000,
                view_box: AnnotationViewBox::default(),
                strokes: vec![AnnotationStroke {
                    id: 1,
                    tool: AnnotationTool::Pen,
                    color: [255, 0, 0, 255],
                    width_milli: 10,
                    points: vec![
                        AnnotationPoint { x: 2500, y: 2500 },
                        AnnotationPoint { x: 7500, y: 7500 },
                    ],
                }],
            },
            AnnotationSnapshot {
                at_ticks: 4_000_000,
                view_box: AnnotationViewBox::default(),
                strokes: vec![],
            },
        ],
    }
}
#[test]
fn source_zoom_follows_cut_and_speed_and_is_not_applied_to_imported_media() {
    let mut p = project();
    p.apply_edit(EditOperation::SetZoomOverride { zoom: zoom() })
        .unwrap();
    let transform = p.timeline_auto_zoom().unwrap().transform_at(3_000_000);
    assert_eq!(transform.scale, 2.0);
    assert_eq!(transform.focus_x, 0.25);
    p.apply_edit(EditOperation::DeleteRange {
        start_ticks: 0,
        end_ticks: 1_000_000,
    })
    .unwrap();
    assert_eq!(
        p.timeline_auto_zoom().unwrap().transform_at(2_000_000),
        transform
    );
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    assert_eq!(
        p.timeline_auto_zoom().unwrap().transform_at(1_000_000),
        transform
    );
    assert_eq!(p.zoom_overrides[0], zoom());
    let source = p
        .assets
        .iter()
        .find(|a| a.id == "asset-screen")
        .unwrap()
        .clone();
    let mut imported = source;
    imported.id = "imported".into();
    imported.relative_path = "other.mp4".into();
    p.assets.push(imported);
    p.apply_edit(EditOperation::AppendAssetToVideoTrack {
        asset_id: "imported".into(),
    })
    .unwrap();
    assert_eq!(
        p.timeline_auto_zoom()
            .unwrap()
            .transform_at(3_500_000)
            .scale,
        1.0
    );
}
#[test]
fn automatic_zoom_suppression_and_reset_are_explicit_and_do_not_rewrite_source_events() {
    let mut p = project();
    p.interactions = vec![InteractionEvent {
        at_ticks: 3_000_000,
        kind: InteractionKind::Click,
        x: 5000,
        y: 5000,
        cursor: CursorAppearance::Arrow,
    }];
    p.auto_zoom = AutoZoomPlan::generate(
        AutoZoomSettings::default(),
        &p.interactions,
        p.duration_ticks,
    );
    let automatic = p.timeline_auto_zoom().unwrap();
    let mut suppressed = zoom();
    suppressed.scale_milli = 1000;
    p.apply_edit(EditOperation::SetZoomOverride { zoom: suppressed })
        .unwrap();
    assert!(p.timeline_auto_zoom().is_none());
    p.apply_edit(EditOperation::RemoveZoomOverride { id: "zoom".into() })
        .unwrap();
    assert_eq!(p.timeline_auto_zoom().unwrap(), automatic);
    assert_eq!(p.interactions.len(), 1);
}

#[test]
fn recording_zoom_switches_survive_trim_speed_and_manifest_roundtrip() {
    let mut p=project();
    p.interactions=[(0,InteractionKind::SmartZoomEnabled),(500_000,InteractionKind::Click),
        (1_000_000,InteractionKind::SmartZoomDisabled),(2_400_000,InteractionKind::Click),
        (4_000_000,InteractionKind::SmartZoomEnabled),(4_200_000,InteractionKind::Click)]
        .into_iter().map(|(at_ticks,kind)|InteractionEvent {at_ticks,kind,x:5000,y:5000,cursor:CursorAppearance::Arrow}).collect();
    p.auto_zoom=AutoZoomPlan::generate(Default::default(),&p.interactions,p.duration_ticks);
    let screen=p.tracks.iter_mut().find(|track|track.kind==TrackKind::Screen).unwrap();
    screen.clips[0].source_start_ticks=2_000_000;
    screen.clips[0].source_duration_ticks=Some(3_000_000);
    screen.clips[0].speed_milli=2000;
    screen.clips[0].duration_ticks=1_500_000;
    let expected=p.timeline_auto_zoom().unwrap();
    assert!(expected.segments.iter().all(|segment|segment.start_ticks>=1_000_000));
    assert_eq!(expected.transform_at(200_000).scale,1.0,"Trim must inherit the earlier off toggle");
    assert!(expected.transform_at(1_300_000).scale>1.0);
    let reloaded=decode_manifest(&serde_json::to_vec(&p).unwrap(),"unused").unwrap();
    assert_eq!(reloaded.timeline_auto_zoom(),Some(expected));
    assert_eq!(reloaded.interactions,p.interactions);
}

fn automatic_zoom_project(motion: AutoZoomMotion) -> ProjectManifest {
    let mut p = project();
    p.interactions = [1_200_000, 1_800_000, 4_200_000]
        .into_iter()
        .enumerate()
        .map(|(index, at_ticks)| InteractionEvent {
            at_ticks,
            kind: InteractionKind::Click,
            x: 2000 + index as u16 * 2500,
            y: 6000,
            cursor: CursorAppearance::Arrow,
        })
        .collect();
    p.auto_zoom = AutoZoomPlan::generate(
        AutoZoomSettings { motion, ..AutoZoomSettings::default() },
        &p.interactions,
        p.duration_ticks,
    );
    p
}

#[test]
fn automatic_zoom_retimes_every_phase_and_focus_at_all_editor_speeds() {
    for motion in [AutoZoomMotion::Smooth, AutoZoomMotion::Responsive] {
        let original = automatic_zoom_project(motion);
        let baseline = original.timeline_auto_zoom().unwrap();
        for speed_milli in [250, 500, 1000, 2000, 3000] {
            let mut p = original.clone();
            p.apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(), speed_milli,
            }).unwrap();
            let retimed = p.timeline_auto_zoom().unwrap();
            let map = |ticks: u64| ticks * 1000 / u64::from(speed_milli);
            assert_eq!(retimed.segments.len(), baseline.segments.len());
            for (source, edited) in baseline.segments.iter().zip(&retimed.segments) {
                assert_eq!(source.scale_milli, edited.scale_milli);
                for (source_tick, edited_tick) in [
                    (source.start_ticks, edited.start_ticks),
                    (source.enter_until_ticks, edited.enter_until_ticks),
                    (source.hold_until_ticks, edited.hold_until_ticks),
                    (source.end_ticks, edited.end_ticks),
                ] {
                    assert!(map(source_tick).abs_diff(edited_tick) <= 4);
                }
                assert_eq!(source.focus.len(), edited.focus.len());
                assert_eq!(edited.focus_glide_ticks.unwrap_or_else(|| motion.focus_glide_ticks()),
                    (motion.focus_glide_ticks() * 1000 + u64::from(speed_milli) / 2) / u64::from(speed_milli));
                for (source, edited) in source.focus.iter().zip(&edited.focus) {
                    assert!(map(source.at_ticks).abs_diff(edited.at_ticks) <= 4);
                    assert_eq!((source.x, source.y), (edited.x, edited.y));
                }
            }
            for source_tick in (0..6_000_000).step_by(25_000) {
                let source = baseline.transform_at(source_tick);
                let edited = retimed.transform_at(map(source_tick));
                assert!((source.scale - edited.scale).abs() < 0.0001);
                // At a rounded segment endpoint, a 1x transform may already
                // have reset its irrelevant focus to the default center.
                if source.scale > 1.0001 {
                    assert!((source.focus_x - edited.focus_x).abs() < 0.0001);
                    assert!((source.focus_y - edited.focus_y).abs() < 0.0001);
                }
            }
            assert_eq!(p.interactions, original.interactions);
            assert_eq!(p.auto_zoom, original.auto_zoom);
        }
    }
}

#[test]
fn splitting_a_same_speed_recording_does_not_restart_automatic_zoom() {
    let mut p = automatic_zoom_project(AutoZoomMotion::Smooth);
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(), speed_milli: 2000,
    }).unwrap();
    let before = p.timeline_auto_zoom().unwrap();
    p.apply_edit(EditOperation::Split {
        clip_id: "clip-screen".into(), timeline_ticks: 800_000,
    }).unwrap();
    assert_eq!(p.timeline_auto_zoom().unwrap(), before);
}

#[test]
fn automatic_zoom_stops_at_speed_boundaries_and_excludes_imported_media() {
    let mut p = automatic_zoom_project(AutoZoomMotion::Smooth);
    p.apply_edit(EditOperation::Split {
        clip_id: "clip-screen".into(), timeline_ticks: 3_000_000,
    }).unwrap();
    let second_id = p.tracks.iter().find(|t| t.kind == TrackKind::Screen)
        .unwrap().clips[1].id.clone();
    p.apply_edit(EditOperation::SetClipSpeed {
        clip_id: second_id, speed_milli: 2000,
    }).unwrap();
    let screen = p.tracks.iter().find(|t| t.kind == TrackKind::Screen).unwrap();
    let boundary = screen.clips[1].timeline_start_ticks;
    let recording_end = boundary + screen.clips[1].duration_ticks;
    let mut imported = p.assets.iter().find(|a| a.id == "asset-screen").unwrap().clone();
    imported.id = "imported".into();
    imported.relative_path = "other.mp4".into();
    p.assets.push(imported);
    p.apply_edit(EditOperation::AppendAssetToVideoTrack { asset_id: "imported".into() }).unwrap();
    let plan = p.timeline_auto_zoom().unwrap();
    assert!(plan.segments.iter().all(|s| s.end_ticks <= boundary || s.start_ticks >= boundary));
    assert!(plan.segments.iter().all(|s| s.end_ticks <= recording_end));
    // The click at source 4.2s is now 0.6s into the second clip;
    // its smooth activation delay is also halved, from 40ms to 20ms.
    let fast = plan.segments.iter().find(|s| s.start_ticks >= boundary).unwrap();
    assert_eq!(fast.start_ticks, boundary + 620_000);
    assert_eq!(plan.transform_at(recording_end + 500_000).scale, 1.0);
}
#[test]
fn overlay_updates_roundtrip_and_invalid_versions_roll_back_atomically() {
    let mut p = project();
    p.apply_edits(&[
        EditOperation::SetZoomOverride { zoom: zoom() },
        EditOperation::SetDrawingDocument {
            asset_id: "asset-annotations".into(),
            document: document(),
        },
    ])
    .unwrap();
    let bytes = serde_json::to_vec(&p).unwrap();
    assert_eq!(decode_manifest(&bytes, "ignored").unwrap(), p);
    let previous = p.clone();
    let mut bad = zoom();
    bad.enter_ticks = 2_000_001;
    assert!(
        p.apply_edits(&[
            EditOperation::ResetDrawingDocument {
                asset_id: "asset-annotations".into()
            },
            EditOperation::SetZoomOverride { zoom: bad }
        ])
        .is_err()
    );
    assert_eq!(p, previous);
    let mut bad = document();
    let duplicate = bad.snapshots[0].strokes[0].clone();
    bad.snapshots[0].strokes.push(duplicate);
    assert!(
        p.apply_edit(EditOperation::SetDrawingDocument {
            asset_id: "asset-annotations".into(),
            document: bad
        })
        .is_err()
    );
    assert_eq!(p, previous);
    let mut bytes = serde_json::to_value(project()).unwrap();
    bytes["schema_version"] = serde_json::json!(14);
    bytes.as_object_mut().unwrap().remove("zoom_overrides");
    bytes.as_object_mut().unwrap().remove("drawing_documents");
    assert_eq!(
        decode_manifest(&serde_json::to_vec(&bytes).unwrap(), "ignored")
            .unwrap()
            .schema_version,
        CURRENT_SCHEMA_VERSION
    );
}

#[test]
fn recorded_drag_survives_trim_speed_roundtrip_and_stops_at_clip_boundaries() {
    let mut source = ProjectManifest::new("drag-source", 4.0, 60);
    source.add_recording_track(TrackKind::Screen, "screen.mp4");
    source.interactions = [(400_000, InteractionKind::PointerDown, 1000, 1000),
        (700_000, InteractionKind::CursorMove, 5000, 6000),
        (900_000, InteractionKind::CursorMove, 9000, 9000),
        (1_200_000, InteractionKind::PointerUp, 9000, 9000),
        (2_500_000, InteractionKind::Click, 5000, 5000)].into_iter()
        .map(|(at_ticks, kind, x, y)| InteractionEvent { at_ticks, kind, x, y, cursor: CursorAppearance::Arrow }).collect();
    source.auto_zoom = AutoZoomPlan::generate(Default::default(), &source.interactions, source.duration_ticks);
    source.validate().unwrap();
    let decoded = decode_manifest(&serde_json::to_vec(&source).unwrap(), "unused").unwrap();
    assert_eq!(decoded, source);
    for speed in [250, 500, 1000, 2000, 3000] {
        let mut edited = source.clone();
        edited.apply_edit(EditOperation::TrimStart { clip_id: "clip-screen".into(), delta_ticks: 100_000 }).unwrap();
        edited.apply_edit(EditOperation::SetTrackSpeed { track_id: "track-screen".into(), speed_milli: speed }).unwrap();
        let plan = edited.timeline_auto_zoom().unwrap();
        assert!(!plan.segments[0].framing.is_empty());
        assert!(plan.segments.iter().all(|s| s.end_ticks <= edited.duration_ticks));
        assert_eq!(edited.interactions, source.interactions);
        assert_eq!(edited.assets, source.assets);
    }
    let mut split = source.clone();
    split.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 800_000 }).unwrap();
    let second = split.tracks[0].clips[1].id.clone();
    split.apply_edit(EditOperation::SetClipSpeed { clip_id: second, speed_milli: 2000 }).unwrap();
    let plan = split.timeline_auto_zoom().unwrap();
    assert!(plan.segments.iter().all(|s| s.end_ticks <= 800_000 || s.start_ticks >= 800_000));
    assert!(plan.segments.iter().filter(|s| s.start_ticks >= 800_000).all(|s| s.framing.is_empty()));
    let mut no_origin = source.clone();
    no_origin.apply_edit(EditOperation::TrimStart { clip_id: "clip-screen".into(), delta_ticks: 500_000 }).unwrap();
    assert!(no_origin.timeline_auto_zoom().unwrap().segments.iter().all(|s| s.framing.is_empty()));
}
#[test]
fn camera_patch_changes_one_segment_only_and_survives_primary_timing_edits() {
    let mut p = project();
    p.apply_edit(EditOperation::Split {
        clip_id: "clip-camera".into(),
        timeline_ticks: 3_000_000,
    })
    .unwrap();
    let second = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Camera)
        .unwrap()
        .clips[1]
        .clone();
    let rect = CompositionRect {
        x_milli: 100,
        y_milli: 200,
        width_milli: 200,
        height_milli: 300,
    };
    p.apply_edit(EditOperation::PatchCameraLayout {
        clip_id: "clip-camera".into(),
        mask: Some(VisualMask::Circle),
        composition: Some(rect),
    })
    .unwrap();
    let camera = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Camera)
        .unwrap();
    assert_eq!(camera.clips[1], second);
    assert_eq!(camera.clips[0].visual.composition, Some(rect));
    let before = p.clone();
    assert!(
        p.apply_edit(EditOperation::PatchCameraLayout {
            clip_id: "clip-screen".into(),
            mask: Some(VisualMask::Circle),
            composition: None
        })
        .is_err()
    );
    assert_eq!(p, before);
    p.apply_edit(EditOperation::DeleteRange {
        start_ticks: 0,
        end_ticks: 1_000_000,
    })
    .unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    let camera = p
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Camera)
        .unwrap();
    assert_eq!(camera.clips[0].visual.mask, VisualMask::Circle);
    assert_eq!(camera.clips[0].visual.composition, Some(rect));
    assert_eq!(camera.clips[1].visual, second.visual);
}
#[test]
fn drawing_versions_use_original_source_clock_and_reset_restores_the_sidecar() {
    let mut p = project();
    let doc = document();
    p.apply_edit(EditOperation::SetDrawingDocument {
        asset_id: "asset-annotations".into(),
        document: doc.clone(),
    })
    .unwrap();
    let original_asset = p
        .assets
        .iter()
        .find(|a| a.id == "asset-annotations")
        .unwrap()
        .clone();
    p.apply_edit(EditOperation::DeleteRange {
        start_ticks: 0,
        end_ticks: 1_000_000,
    })
    .unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(),
        speed_milli: 2000,
    })
    .unwrap();
    assert_eq!(p.drawing_document("asset-annotations"), Some(&doc));
    assert_eq!(
        p.assets
            .iter()
            .find(|a| a.id == "asset-annotations")
            .unwrap(),
        &original_asset
    );
    p.apply_edit(EditOperation::ResetDrawingDocument {
        asset_id: "asset-annotations".into(),
    })
    .unwrap();
    assert!(p.drawing_document("asset-annotations").is_none());
}

#[test]
fn invalid_overlay_bounds_targets_and_overlapping_ranges_cannot_change_the_project() {
    let base = project();
    let assert_denied = |operation| {
        let mut p = base.clone();
        assert!(p.apply_edit(operation).is_err());
        assert_eq!(p, base);
    };
    for mutate in [
        |v: &mut ZoomOverride| v.end_ticks = v.start_ticks,
        |v: &mut ZoomOverride| v.end_ticks = 6_000_001,
        |v: &mut ZoomOverride| v.enter_ticks = u64::MAX,
        |v: &mut ZoomOverride| v.scale_milli = 4001,
        |v: &mut ZoomOverride| v.focus_x = 10001,
    ] {
        let mut v = zoom();
        mutate(&mut v);
        assert_denied(EditOperation::SetZoomOverride { zoom: v });
    }
    let mut p = base.clone();
    p.apply_edit(EditOperation::SetZoomOverride { zoom: zoom() })
        .unwrap();
    let before = p.clone();
    let mut overlapping = zoom();
    overlapping.id = "other".into();
    assert!(
        p.apply_edit(EditOperation::SetZoomOverride { zoom: overlapping })
            .is_err()
    );
    assert_eq!(p, before);
    assert_denied(EditOperation::PatchCameraLayout {
        clip_id: "clip-camera".into(),
        mask: None,
        composition: Some(CompositionRect {
            x_milli: 900,
            y_milli: 0,
            width_milli: 200,
            height_milli: 200,
        }),
    });
    assert_denied(EditOperation::SetDrawingDocument {
        asset_id: "asset-screen".into(),
        document: document(),
    });
    for mutate in [
        |doc: &mut AnnotationDocument| doc.version = 2,
        |doc: &mut AnnotationDocument| doc.snapshots[0].at_ticks = 7_000_000,
        |doc: &mut AnnotationDocument| doc.snapshots[0].view_box.width = 0,
        |doc: &mut AnnotationDocument| doc.snapshots[0].strokes[0].points[0].x = 10001,
        |doc: &mut AnnotationDocument| doc.snapshots[0].strokes[0].width_milli = 0,
    ] {
        let mut doc = document();
        mutate(&mut doc);
        assert_denied(EditOperation::SetDrawingDocument {
            asset_id: "asset-annotations".into(),
            document: doc,
        });
    }
}

#[test]
fn reordered_recording_clips_keep_zoom_and_drawing_source_ownership() {
    let mut p=project();
    p.apply_edit(EditOperation::SetZoomOverride {zoom:zoom()}).unwrap();
    p.apply_edit(EditOperation::SetDrawingDocument {asset_id:"asset-annotations".into(),document:document()}).unwrap();
    p.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:3_000_000}).unwrap();
    let right=p.tracks[0].clips[1].id.clone();
    p.apply_edit(EditOperation::Move {clip_id:right,delta_ticks:-3_000_000}).unwrap();
    let plan=p.timeline_auto_zoom().unwrap();
    assert_eq!(plan.transform_at(500_000).scale,2.0);
    assert_eq!(plan.transform_at(5_500_000).scale,2.0);
    assert_eq!(plan.transform_at(3_500_000).scale,1.0);
    let annotations=p.tracks.iter().find(|t|t.kind==TrackKind::Annotations).unwrap();
    let first=annotations.clips.iter().find(|c|c.timeline_start_ticks==0).unwrap();
    assert_eq!(first.source_start_ticks,3_000_000);
    let doc=p.drawing_document("asset-annotations").unwrap();
    assert_eq!(doc.scene_at(first.source_start_ticks+500_000).len(),1);
    assert_eq!(p.zoom_overrides[0],zoom());
    assert_eq!(doc,&document());
}
