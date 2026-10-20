use super::*;

fn event(time:f64,kind:InteractionKind,x:u16,y:u16)->InteractionEvent {
    InteractionEvent {at_ticks:seconds_to_ticks(time),kind,x,y,cursor:CursorAppearance::Arrow}
}

fn fixture()->ProjectManifest {
    let mut project=ProjectManifest::new("follow",8.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::Audio,"music.wav");
    project.output_canvas.aspect=OutputAspect::Portrait;
    project.output_canvas.framing.fit=CanvasFit::Fill;
    project.interactions=vec![event(0.0,InteractionKind::CursorMove,5000,5000),
        event(1.0,InteractionKind::CursorMove,1500,5000),event(1.1,InteractionKind::TypingActivity,1500,5000),
        event(1.1,InteractionKind::CaretActivity,8500,5000),event(1.3,InteractionKind::CursorMove,1510,5000),
        event(1.4,InteractionKind::CaretActivity,8500,5000)];
    project
}

fn enable(project:&mut ProjectManifest,mode:CanvasFollowMode) {
    project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode,source_aspect_milli:1778})}).unwrap();
}

#[test]
fn modes_prioritize_caret_or_mouse_and_hold_when_idle() {
    let mut mouse=fixture();enable(&mut mouse,CanvasFollowMode::Mouse);
    assert!(mouse.canvas_follow_position_at(3_000_000).unwrap().0<0.02);
    for mode in [CanvasFollowMode::Typing,CanvasFollowMode::Smart] {
        let mut project=fixture();enable(&mut project,mode);
        assert!(project.canvas_follow_position_at(3_000_000).unwrap().0>0.98);
        let at_idle=project.canvas_follow_position_at(5_000_000).unwrap();
        assert_eq!(project.canvas_follow_position_at(7_000_000).unwrap(),at_idle,"Idle must not snap back to the parked mouse");
    }
}

#[test]
fn stationary_jitter_and_future_activity_do_not_move_the_crop_early() {
    let mut project=fixture();project.interactions=(0..50).map(|n|event(n as f64/10.0,InteractionKind::CursorMove,5000+(n%4)*10,5000)).collect();
    project.interactions.push(event(5.0,InteractionKind::CursorMove,8500,5000));
    enable(&mut project,CanvasFollowMode::Mouse);
    for ticks in [0,1_000_000,4_500_000,4_999_999,5_000_000] {
        assert!((project.canvas_follow_position_at(ticks).unwrap().0-0.5).abs()<0.001,"Future events must not cause anticipatory drift");
    }
    assert!(project.canvas_follow_position_at(6_500_000).unwrap().0>0.98);
    let points=&project.canvas_follow.as_ref().unwrap().points;
    assert!(points.len()<30,"Static input must not create a per-sample plan");
}

#[test]
fn typing_falls_back_to_recorded_pointer_and_unsupported_inputs_fail_closed() {
    let mut project=fixture();project.interactions.retain(|event|event.kind!=InteractionKind::CaretActivity);
    enable(&mut project,CanvasFollowMode::Typing);
    assert!(project.canvas_follow_position_at(3_000_000).unwrap().0<0.02);
    project.interactions.clear();project.canvas_follow=None;let before=project.clone();
    assert!(project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode:CanvasFollowMode::Smart,source_aspect_milli:1778})}).is_err());
    assert_eq!(project,before);
    let mut project=fixture();let before=project.clone();
    assert!(project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode:CanvasFollowMode::Smart,source_aspect_milli:0})}).is_err());
    assert_eq!(project,before);
}

#[test]
fn moving_caret_follows_both_directions_with_a_parked_mouse_without_retiming_media() {
    for mode in [CanvasFollowMode::Typing,CanvasFollowMode::Smart] {
        let mut project=fixture();
        project.interactions=vec![event(0.0,InteractionKind::CursorMove,1500,5000),
            event(1.0,InteractionKind::TypingActivity,1500,5000),
            event(1.1,InteractionKind::CaretActivity,8500,5000),
            event(3.0,InteractionKind::CaretActivity,1500,5000),
            event(5.0,InteractionKind::CaretActivity,8500,5000)];
        let before=project.clone();
        enable(&mut project,mode);
        assert!(project.canvas_follow_position_at(2_500_000).unwrap().0>0.98);
        assert!(project.canvas_follow_position_at(4_500_000).unwrap().0<0.02);
        assert!(project.canvas_follow_position_at(6_500_000).unwrap().0>0.98);
        assert_eq!(project.interactions,before.interactions);
        assert_eq!(project.tracks,before.tracks,"Framing must not edit source clips or imported audio");
        assert_eq!(project.duration_ticks,before.duration_ticks);
    }
}

#[test]
fn splits_speed_seeks_and_unrelated_clips_keep_their_own_source_clocks() {
    let mut project=fixture();enable(&mut project,CanvasFollowMode::Mouse);
    let plan=project.canvas_follow.clone();let metadata=project.interactions.clone();let before=project.clone();
    let at=project.canvas_follow_position_at(3_000_000).unwrap();
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:4_000_000}).unwrap();
    assert_eq!(project.canvas_follow_position_at(3_000_000).unwrap(),at);
    project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
    assert_eq!(project.canvas_follow_position_at(1_500_000).unwrap(),at);
    assert_eq!(project.canvas_follow,plan);assert_eq!(project.interactions,metadata);
    let replay=project.canvas_follow_position_at(1_500_000);let _=project.canvas_follow_position_at(500_000);
    assert_eq!(project.canvas_follow_position_at(1_500_000),replay);
    let mut asset=before.assets[0].clone();asset.id="external".into();asset.relative_path="external.mp4".into();asset.duration_ticks=2_000_000;
    project.assets.push(asset);project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"external".into()}).unwrap();
    assert!(project.canvas_follow_position_at(4_500_000).is_none(),"Imported video must not inherit recording activity");
    assert_eq!(project.canvas_follow,plan);
}

#[test]
fn follow_roundtrips_preserves_zoom_settings_and_is_only_active_in_portrait_fill() {
    let mut project=fixture();project.auto_zoom=AutoZoomPlan::generate(AutoZoomSettings::default(),&project.interactions,project.duration_ticks);
    let zoom=project.auto_zoom.clone();let before=project.clone();assert!(before.timeline_auto_zoom().is_none());enable(&mut project,CanvasFollowMode::Smart);
    assert_eq!(project.auto_zoom,zoom);assert!(project.timeline_auto_zoom().is_none());
    assert_eq!(project.tracks,before.tracks);assert_eq!(project.assets,before.assets);assert_eq!(project.duration_ticks,before.duration_ticks);
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"open").unwrap(),project);
    project.output_canvas.framing.fit=CanvasFit::Fit;assert!(!project.canvas_follow_active());
    assert_eq!(project.auto_zoom,zoom);assert!(project.canvas_follow_position_at(2_000_000).is_none());
    project.output_canvas.framing.fit=CanvasFit::Fill;project.output_canvas.aspect=OutputAspect::Square;
    assert!(!project.canvas_follow_active());project.output_canvas.aspect=OutputAspect::Portrait;
    project.apply_edit(EditOperation::SetCanvasFollow {settings:None}).unwrap();assert_eq!(project.auto_zoom,zoom);
    assert_eq!(project.timeline_auto_zoom(),before.timeline_auto_zoom());
    project.output_canvas.framing.fit=CanvasFit::Fit;
    assert!(project.timeline_auto_zoom().is_some(),"Leaving portrait Fill restores the saved zoom");
}

#[test]
fn off_in_portrait_fill_keeps_saved_auto_zoom_suspended_across_reload_and_speed() {
    let mut project=fixture();
    project.auto_zoom=AutoZoomPlan::generate(AutoZoomSettings::default(),&project.interactions,project.duration_ticks);
    assert!(project.auto_zoom.is_some());
    let before=project.clone();
    for mode in [CanvasFollowMode::Mouse,CanvasFollowMode::Typing,CanvasFollowMode::Smart] {
        enable(&mut project,mode);
        project.apply_edit(EditOperation::SetCanvasFollow {settings:None}).unwrap();
        assert!(project.canvas_owns_motion());assert!(!project.canvas_follow_active());
        assert!(project.timeline_auto_zoom().is_none());
        assert!(project.canvas_follow_position_at(1_500_000).is_none());
        assert_eq!(project.auto_zoom,before.auto_zoom);assert_eq!(project.interactions,before.interactions);
        assert_eq!(project.tracks,before.tracks);assert_eq!(project.duration_ticks,before.duration_ticks);
        project=decode_manifest(&encode_manifest(&project).unwrap(),"off-reload").unwrap();
        assert!(project.timeline_auto_zoom().is_none());assert_eq!(project.auto_zoom,before.auto_zoom);
    }
    project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:3000}).unwrap();
    assert!(project.timeline_auto_zoom().is_none());assert_eq!(project.auto_zoom,before.auto_zoom);
    project.output_canvas.aspect=OutputAspect::Source;
    assert!(project.timeline_auto_zoom().is_some());
}

#[test]
fn automatic_zoom_outside_standard_portrait_fill_is_unchanged() {
    let mut project=fixture();
    project.auto_zoom=AutoZoomPlan::generate(AutoZoomSettings::default(),&project.interactions,project.duration_ticks);
    let stored=project.auto_zoom.clone();
    for aspect in [OutputAspect::Source,OutputAspect::Wide,OutputAspect::Square,OutputAspect::Portrait] {
        for fit in [CanvasFit::Fit,CanvasFit::Fill] {
            project.output_canvas.aspect=aspect;project.output_canvas.framing.fit=fit;
            assert_eq!(project.timeline_auto_zoom().is_none(),aspect==OutputAspect::Portrait&&fit==CanvasFit::Fill);
            assert_eq!(project.auto_zoom,stored);
        }
    }
    project.output_canvas.reels=ReelsLayout::CameraTop;
    assert!(!project.canvas_owns_motion());assert!(project.timeline_auto_zoom().is_some());
}

#[test]
fn padding_replans_edge_coverage_and_old_projects_default_to_manual() {
    let mut project=fixture();enable(&mut project,CanvasFollowMode::Mouse);
    let old=project.canvas_follow.clone();project.apply_edit(EditOperation::PatchOutputCanvas {aspect:None,background_rgb:None,padding_percent:Some(20)}).unwrap();
    assert_ne!(project.canvas_follow,old);
    let extent=project.canvas_follow_view_aspect()/1.778;
    let expected=((0.15-extent/2.0)/(1.0-extent)).clamp(0.0,1.0);
    assert!((project.canvas_follow_position_at(3_000_000).unwrap().0-expected).abs()<0.005);
    let mut value=serde_json::to_value(fixture()).unwrap();value["schema_version"]=25.into();value.as_object_mut().unwrap().remove("canvas_follow");
    let old=decode_manifest(&serde_json::to_vec(&value).unwrap(),"old").unwrap();assert!(old.canvas_follow.is_none());
    let mut invalid=project.clone();invalid.canvas_follow.as_mut().unwrap().points.clear();assert!(invalid.validate().is_err());
    invalid=project.clone();invalid.canvas_follow.as_mut().unwrap().source_asset_id="missing".into();assert!(invalid.validate().is_err());
}

#[test]
fn transition_crop_is_continuous_across_an_unrelated_incoming_clip() {
    let mut project=fixture();enable(&mut project,CanvasFollowMode::Mouse);
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:4_000_000}).unwrap();
    let mut asset=project.assets[0].clone();asset.id="other".into();asset.relative_path="other.mp4".into();project.assets.push(asset);
    project.tracks[0].clips[1].asset_id="other".into();
    project.apply_edit(EditOperation::SetTransition {clip_id:"clip-screen".into(),transition:Some(ClipTransition {kind:TransitionKind::Fade,duration_ticks:800_000,inserted:false,speed_base_duration_ticks:None})}).unwrap();
    let before=project.canvas_follow_position_at(3_999_999).unwrap();let after=project.canvas_follow_position_at(4_000_000).unwrap();
    assert!((before.0-after.0).abs()<0.0001,"No crop jump at the transition midpoint");
    assert!(project.canvas_follow_position_at(5_000_000).is_none());
}

#[test]
fn motion_is_event_driven_and_advances_at_high_refresh_without_a_sampling_grid() {
    let mut project=fixture();
    project.interactions=vec![event(0.0,InteractionKind::CursorMove,5000,5000),
        event(1.003,InteractionKind::CursorMove,8500,5000)];
    enable(&mut project,CanvasFollowMode::Mouse);
    let plan=project.canvas_follow.as_ref().unwrap();
    assert_eq!(plan.version,7);assert_eq!(plan.points.len(),2);
    assert_eq!(plan.points[1].at_ticks,1_003_000,"Never round metadata onto a 100 ms grid");
    assert_eq!(plan.position_at(1_003_000),(5000.0,5000.0));
    let mut previous=5000.0;
    for frame in 1..=24 {
        let time=1_003_000+(f64::from(frame)/240.0*1_000_000.0).round() as u64;
        let current=plan.position_at(time).0;
        assert!(current>previous,"Every 240 Hz refresh advances immediately after the event");
        previous=current;
    }
    let old=plan.clone();project.frame_rate.numerator=240;
    enable(&mut project,CanvasFollowMode::Mouse);assert_eq!(project.canvas_follow.as_ref().unwrap(),&old,"Plan must not inherit a project-FPS sampling cap");
    project.assets[0].duration_ticks=86_400_000_000;
    enable(&mut project,CanvasFollowMode::Mouse);
    assert_eq!(project.canvas_follow.as_ref().unwrap().points,old.points,"Idle duration must not reduce precision or generate timed samples");
}

#[test]
fn old_enabled_sampling_plans_upgrade_when_original_metadata_is_available() {
    let mut project=fixture();enable(&mut project,CanvasFollowMode::Smart);
    for version in [1,2,3,4,5,6] {
        let mut value=serde_json::to_value(&project).unwrap();value["schema_version"]=26.into();
        value["canvas_follow"]["version"]=version.into();
        if version==1 {
            value["canvas_follow"].as_object_mut().unwrap().remove("smoothing_ticks");
            for point in value["canvas_follow"]["points"].as_array_mut().unwrap(){point.as_object_mut().unwrap().remove("target");}
        }
        let loaded=decode_manifest(&serde_json::to_vec(&value).unwrap(),"old").unwrap();
        assert_eq!(loaded.canvas_follow,project.canvas_follow);
        assert_eq!(loaded.tracks,project.tracks);assert_eq!(loaded.auto_zoom,project.auto_zoom);
        let mut invalid=loaded;invalid.canvas_follow.as_mut().unwrap().points[0].target=None;
        assert!(invalid.validate().is_err());
        // Keep a valid legacy plan if the original metadata is unavailable.
        value["interactions"]=serde_json::json!([]);
        let retained=decode_manifest(&serde_json::to_vec(&value).unwrap(),"old").unwrap();
        assert_eq!(retained.canvas_follow.unwrap().version,version as u32);
    }
}

#[test]
fn steady_mouse_motion_tracks_every_event_after_activation_in_both_directions() {
    let mut trajectories=Vec::new();
    for direction in [-1i32,1] {
        let mut project=fixture();
        project.interactions=(0..=240).map(|frame|event(f64::from(frame)/120.0,InteractionKind::CursorMove,
            (5000+direction*frame*12) as u16,5000)).collect();
        enable(&mut project,CanvasFollowMode::Smart);
        let plan=project.canvas_follow.unwrap();
        let first=plan.points[1].at_ticks;
        let moves=project.interactions.iter().filter(|event|event.at_ticks>=first).count();
        assert_eq!(plan.points.len()-1,moves,"Must keep tracking after activation instead of waiting to cross the dead zone again");
        for pair in plan.points[1..].windows(2) {
            assert!((pair[1].at_ticks-pair[0].at_ticks)<=8_334,"No repeated wait/recenter pulses during continuous motion");
            assert!((i32::from(pair[1].target.unwrap()[0])-i32::from(pair[0].target.unwrap()[0]))*direction>0);
        }
        trajectories.push(plan);
    }
    for frame in 0..=480 {
        let ticks=(f64::from(frame)/240.0*1_000_000.0).round() as u64;
        let left=trajectories[0].position_at(ticks).0;let right=trajectories[1].position_at(ticks).0;
        assert!((left+right-10_000.0).abs()<=1.0,"Mirrored mouse movement must have symmetric framing response");
    }
}

#[test]
fn active_tracking_retargets_on_reversal_but_releases_after_idle() {
    let mut project=fixture();project.interactions=vec![
        event(0.0,InteractionKind::CursorMove,5000,5000),
        event(0.5,InteractionKind::CursorMove,6500,5000),
        event(0.55,InteractionKind::CursorMove,6800,5000),
        event(0.6,InteractionKind::CursorMove,7000,5000),
        event(0.65,InteractionKind::CursorMove,6800,5000),
        event(3.0,InteractionKind::CursorMove,6830,5000),
        event(3.1,InteractionKind::CursorMove,6800,5000),
    ];enable(&mut project,CanvasFollowMode::Mouse);
    let plan=project.canvas_follow.unwrap();
    let reverse=plan.points.iter().find(|point|point.at_ticks==650_000).expect("Reversal should retarget immediately, not wait for another dead-zone crossing");
    assert!(reverse.target.unwrap()[0]<plan.points.iter().find(|point|point.at_ticks==600_000).unwrap().target.unwrap()[0]);
    assert!(plan.points.iter().all(|point|point.at_ticks<3_000_000),"Small idle jitter must not restart tracking");
    assert_eq!(plan.position_at(5_000_000),plan.position_at(7_000_000));
}

#[test]
fn actual_crop_reverses_immediately_without_drifting_toward_the_old_target() {
    for mode in [CanvasFollowMode::Mouse,CanvasFollowMode::Smart] {
        for direction in [-1i32,1] {
            let mut project=fixture();project.interactions=vec![
                event(0.0,InteractionKind::CursorMove,5000,5000),
                event(0.5,InteractionKind::CursorMove,(5000+direction*1500) as u16,5000),
                event(0.55,InteractionKind::CursorMove,(5000+direction*1800) as u16,5000),
                event(0.6,InteractionKind::CursorMove,(5000+direction*2000) as u16,5000),
                event(0.65,InteractionKind::CursorMove,(5000+direction*1800) as u16,5000),
                event(0.7,InteractionKind::CursorMove,(5000+direction*1600) as u16,5000),
            ];enable(&mut project,mode);
            let plan=project.canvas_follow.unwrap();
            let at_turn=plan.position_at(650_000).0;
            assert!((plan.position_at(640_000).0-at_turn)*f64::from(direction)<0.0,"Fixture must be moving toward the old target");
            let mut previous=at_turn;
            for frame in 1..=24 {
                let ticks=650_000+(f64::from(frame)/240.0*1_000_000.0).round() as u64;
                let current=plan.position_at(ticks).0;
                assert!((current-previous)*f64::from(direction)<0.0,
                    "Actual crop must reverse on the next frame, not merely change its target: {mode:?}, direction {direction}, frame {frame}");
                previous=current;
            }
            assert!((plan.position_at(649_999).0-at_turn).abs()<=1.0,"Reversal must not teleport the crop");
            let replay=plan.position_at(700_000);let _=plan.position_at(100_000);
            assert_eq!(plan.position_at(700_000),replay);
        }
    }
}

#[test]
fn pointer_can_pan_back_from_a_clamped_edge_without_crossing_the_view_center() {
    for direction in [-1i32,1] {
        let mut project=fixture();project.interactions=vec![
            event(0.0,InteractionKind::CursorMove,5000,5000),
            event(0.5,InteractionKind::CursorMove,(5000+direction*4900) as u16,5000),
            event(0.6,InteractionKind::CursorMove,(5000+direction*4700) as u16,5000),
            event(0.65,InteractionKind::CursorMove,(5000+direction*4500) as u16,5000),
        ];enable(&mut project,CanvasFollowMode::Smart);
        let plan=project.canvas_follow.unwrap();
        let at=plan.position_at(600_000).0;
        assert!((plan.position_at(610_000).0-at)*f64::from(direction)<0.0,
            "Edge reversal should respond before the pointer crosses the visible frame center");
    }
}

#[test]
fn reversal_response_and_source_clock_mapping_are_preserved_at_one_and_three_x() {
    for direction in [-1i32,1] {
        let mut project=fixture();project.interactions=vec![
            event(0.0,InteractionKind::CursorMove,5000,5000),
            event(0.5,InteractionKind::CursorMove,(5000+direction*1500) as u16,5000),
            event(0.55,InteractionKind::CursorMove,(5000+direction*1800) as u16,5000),
            event(0.6,InteractionKind::CursorMove,(5000+direction*2000) as u16,5000),
            event(0.65,InteractionKind::CursorMove,(5000+direction*1800) as u16,5000),
            event(0.7,InteractionKind::CursorMove,(5000+direction*1600) as u16,5000),
        ];enable(&mut project,CanvasFollowMode::Smart);
        let original=project.clone();
        for speed in [1000,3000] {
            project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:speed}).unwrap();
            let scale=f64::from(speed)/1000.0;
            assert_eq!(project.canvas_follow,original.canvas_follow,"Speed must map, not rebuild, the saved source plan");
            let mut previous=project.canvas_follow_position_at(seconds_to_ticks(0.65/scale)).unwrap().0;
            // Sample every display frame at the faster project speed too.
            for frame in 1..=8 {
                let project_time=0.65/scale+f64::from(frame)/240.0;
                let crop=project.canvas_follow_position_at(seconds_to_ticks(project_time)).unwrap().0;
                let source_crop=original.canvas_follow_position_at(seconds_to_ticks(project_time*scale)).unwrap().0;
                assert!((crop-source_crop).abs()<0.0003,"Framing must use the same source moment at {speed} speed");
                assert!((crop-previous)*f64::from(direction)<0.0,"No old-direction drift or wait at {speed} speed");
                previous=crop;
            }
        }
    }
}

#[test]
fn small_reversal_steps_accumulate_without_treating_one_pixel_jitter_as_a_turn() {
    let mut project=fixture();project.interactions=vec![
        event(0.0,InteractionKind::CursorMove,5000,5000),
        event(0.5,InteractionKind::CursorMove,3500,5000),
        event(0.55,InteractionKind::CursorMove,3200,5000),
        event(0.6,InteractionKind::CursorMove,3000,5000),
        event(0.61,InteractionKind::CursorMove,3010,5000),
        event(0.62,InteractionKind::CursorMove,3020,5000),
        event(0.63,InteractionKind::CursorMove,3030,5000),
        event(0.64,InteractionKind::CursorMove,3040,5000),
    ];enable(&mut project,CanvasFollowMode::Smart);
    let plan=project.canvas_follow.unwrap();
    assert!(plan.points.iter().all(|point|point.at_ticks!=610_000),"Ignore a tiny wobble");
    let at=plan.position_at(640_000).0;
    assert!(plan.position_at(650_000).0>at,"Accumulated slow movement must reverse framing, even if each individual step is small");
}
