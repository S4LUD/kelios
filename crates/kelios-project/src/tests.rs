use super::*;

#[test]
fn ambient_canvas_round_trips_migrates_and_rejects_invalid_edits_atomically() {
    let mut project=ProjectManifest::new("ambient",2.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    let tracks=project.tracks.clone();
    for mode in [CanvasBackgroundMode::VideoFill,CanvasBackgroundMode::BlurredVideo,CanvasBackgroundMode::Color] {
        let settings=CanvasAmbient {mode,blur_percent:65,dim_percent:30};
        let operation=serde_json::from_value(serde_json::to_value(EditOperation::SetCanvasAmbient {settings}).unwrap()).unwrap();
        project.apply_edit(operation).unwrap();
        assert_eq!(project.output_canvas.ambient,settings);
        let saved=serde_json::to_string(&project).unwrap();
        assert_eq!(decode_manifest(saved.as_bytes(),"ambient").unwrap().output_canvas.ambient,settings);
    }
    assert_eq!(tracks,project.tracks);
    let before=project.clone();
    for settings in [CanvasAmbient {blur_percent:101,..Default::default()},CanvasAmbient {dim_percent:101,..Default::default()}] {
        assert!(project.apply_edit(EditOperation::SetCanvasAmbient {settings}).is_err());
        assert_eq!(project,before);
    }
    let mut legacy=serde_json::to_value(project).unwrap();
    legacy["schema_version"]=serde_json::json!(21);
    legacy["output_canvas"].as_object_mut().unwrap().remove("ambient");
    let migrated=decode_manifest(legacy.to_string().as_bytes(),"ambient").unwrap();
    assert_eq!(migrated.schema_version,CURRENT_SCHEMA_VERSION);
    assert_eq!(migrated.output_canvas.ambient,CanvasAmbient::default());
    legacy["schema_version"]=serde_json::json!(CURRENT_SCHEMA_VERSION+1);
    assert!(decode_manifest(legacy.to_string().as_bytes(),"ambient").is_err());
}

#[test]
fn duplicate_main_video_preserves_trim_settings_and_syncs_recording_sidecars() {
    let mut project=ProjectManifest::new("duplicate-video",4.0,30);
    for (kind,path) in [(TrackKind::Screen,"screen.mp4"),(TrackKind::Microphone,"mic.wav"),(TrackKind::SystemAudio,"system.wav"),(TrackKind::Camera,"camera.mp4")] {project.add_recording_track(kind,path);}
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:2_000_000}).unwrap();
    project.apply_edit(EditOperation::TrimStart {clip_id:"clip-screen".into(),delta_ticks:500_000}).unwrap();
    project.apply_edit(EditOperation::SetClipSpeed {clip_id:"clip-screen".into(),speed_milli:500}).unwrap();
    let before=project.clone();
    let original=before.tracks[0].clips[0].clone();
    let operation=EditOperation::DuplicateVideo {clip_id:original.id.clone()};
    let operation=serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.tracks[0].clips.len(),3);
    let copy=&project.tracks[0].clips[1];
    assert_ne!(copy.id,original.id);
    let mut expected=original.clone();expected.id=copy.id.clone();expected.timeline_start_ticks=original.timeline_start_ticks+original.duration_ticks;
    assert_eq!(copy,&expected);
    assert_eq!(project.duration_ticks,before.duration_ticks+original.duration_ticks);
    assert_eq!(project.assets,before.assets);
    for track in &project.tracks[1..] {
        assert_eq!(track.clips.len(),3);
        assert_eq!(track.clips[1].timeline_start_ticks,copy.timeline_start_ticks);
        assert_eq!(track.clips[1].source_start_ticks,copy.source_start_ticks);
        assert_eq!(track.clips[1].source_duration_ticks(),copy.source_duration_ticks());
        assert_eq!(track.clips[1].speed_milli,copy.speed_milli);
    }
    project.validate().unwrap();
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"duplicate-video").unwrap(),project);
}

#[test]
fn duplicate_video_rejects_non_main_clips_without_mutating_the_project() {
    let mut project=ProjectManifest::new("duplicate-invalid",1.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::Microphone,"mic.wav");
    let original=project.clone();
    for id in ["clip-microphone","missing"] {
        assert!(project.apply_edit(EditOperation::DuplicateVideo {clip_id:id.into()}).is_err());
        assert_eq!(project,original);
    }
}

#[test]
fn imported_audio_splits_into_independent_clips_with_valid_fades_and_source_offsets() {
    let mut project=audio_layer_project();
    let id=project.tracks[2].clips[0].id.clone();
    project.tracks[2].clips[0].audio=AudioAdjustment{gain_milli:800,muted:true,fade_in_ticks:1_500_000,fade_out_ticks:1_500_000};
    let before=project.clone();
    project.apply_edit(EditOperation::Split{clip_id:id,timeline_ticks:1_000_000}).unwrap();
    let left=&project.tracks[2].clips[0];
    let right=&project.tracks[2].clips[1];
    assert_eq!((left.duration_ticks,right.duration_ticks),(1_000_000,2_000_000));
    assert_eq!((left.source_start_ticks,right.source_start_ticks),(0,1_000_000));
    assert_eq!(left.source_duration_ticks()+right.source_duration_ticks(),3_000_000);
    assert_eq!((left.audio.fade_in_ticks,left.audio.fade_out_ticks),(1_000_000,0));
    assert_eq!((right.audio.fade_in_ticks,right.audio.fade_out_ticks),(0,1_500_000));
    assert_eq!((right.audio.gain_milli,right.audio.muted),(800,true));
    let right_id=right.id.clone();
    let target=project.tracks[3].id.clone();
    project.apply_edit(EditOperation::MoveAudioToTrack{clip_id:right_id.clone(),track_id:target,timeline_start_ticks:3_000_000}).unwrap();
    project.apply_edit(EditOperation::DeleteClip{clip_id:right_id}).unwrap();
    assert_eq!(project.assets,before.assets);
    project.validate().unwrap();
}

fn audio_layer_project() -> ProjectManifest {
    let mut project=ProjectManifest::new("audio-layers",20.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::Microphone,"mic.wav");
    project.assets.push(ProjectAsset{id:"sound".into(),kind:AssetKind::Audio,display_name:Some("Sound".into()),is_element:false,generated:false,relative_path:"sound.wav".into(),duration_ticks:3_000_000,waveform:None});
    for start in [0,6_000_000,0] {
        project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"sound".into(),timeline_start_ticks:start,as_element:false}).unwrap();
    }
    project
}

#[test]
fn audio_layers_reuse_gaps_move_transactionally_and_retire_empty_lanes() {
    let mut project=audio_layer_project();
    assert_eq!(project.tracks.len(),4);
    assert_eq!(project.tracks[2].clips.len(),2);
    let target=project.tracks[2].id.clone();
    project.tracks[3].clips[0].audio=AudioAdjustment{gain_milli:750,muted:true,fade_in_ticks:200_000,fade_out_ticks:300_000};
    let mut clip=project.tracks[3].clips[0].clone();
    let before=project.clone();
    for (track,start) in [(target.clone(),1),(target.clone(),3_000_001),(project.tracks[0].id.clone(),3_000_000),(project.tracks[1].id.clone(),3_000_000),("missing".into(),3_000_000),(target.clone(),u64::MAX)] {
        assert!(project.apply_edit(EditOperation::MoveAudioToTrack{clip_id:clip.id.clone(),track_id:track,timeline_start_ticks:start}).is_err());
        assert_eq!(project,before);
    }
    let operation=EditOperation::MoveAudioToTrack{clip_id:clip.id.clone(),track_id:target,timeline_start_ticks:3_000_000};
    let operation:EditOperation=serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.tracks.len(),3);
    clip.timeline_start_ticks=3_000_000;
    assert_eq!(project.tracks[2].clips[1],clip);
    assert_eq!(project.assets,before.assets);
    assert_eq!(project.tracks[..2],before.tracks[..2]);
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"reopened").unwrap(),project);
}

#[test]
fn audio_duplicate_preserves_edits_and_cannot_duplicate_capture_tracks() {
    let mut project=audio_layer_project();
    project.tracks[2].clips[0].audio.gain_milli=600;
    let clip=project.tracks[2].clips[0].clone();
    let before=project.clone();
    let operation=EditOperation::DuplicateAudio{clip_id:clip.id.clone()};
    let operation:EditOperation=serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    let copy=project.tracks.last().unwrap().clips[0].clone();
    assert_ne!(copy.id,clip.id);
    let mut expected=clip;expected.id=copy.id.clone();
    assert_eq!(copy,expected);
    assert_eq!(project.assets,before.assets);
    assert_eq!(project.duration_ticks,before.duration_ticks);
    project.apply_edit(EditOperation::DeleteClip{clip_id:copy.id}).unwrap();
    assert_eq!(project,before);
    for id in ["clip-screen","clip-microphone","missing"] {
        assert!(project.apply_edit(EditOperation::DuplicateAudio{clip_id:id.into()}).is_err());
        assert_eq!(project,before);
    }
}

#[test]
fn audio_moves_extend_the_timeline_and_preserve_unrelated_clips() {
    let mut project=audio_layer_project();
    let before=project.clone();
    let id=project.tracks[3].clips[0].id.clone();
    let track=project.tracks[3].id.clone();
    project.apply_edit(EditOperation::MoveAudioToTrack{clip_id:id,track_id:track,timeline_start_ticks:20_000_000}).unwrap();
    assert_eq!(project.duration_ticks,23_000_000);
    assert_eq!(&project.tracks[..3],&before.tracks[..3]);
    assert_eq!(project.assets,before.assets);
}

#[test]
fn audio_trimming_cannot_overlap_neighbors_and_fades_remain_valid() {
    let mut project=audio_layer_project();
    let id=project.tracks[2].clips[1].id.clone();
    project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:1_000_000}).unwrap();
    let before=project.clone();
    assert!(project.apply_edit(EditOperation::TrimStart{clip_id:id.clone(),delta_ticks:-4_000_000}).is_err());
    assert_eq!(project,before);
    project.tracks[2].clips[1].audio.fade_in_ticks=1_000_000;
    project.tracks[2].clips[1].audio.fade_out_ticks=1_000_000;
    project.apply_edit(EditOperation::TrimEnd{clip_id:id,delta_ticks:1_000_000}).unwrap();
    let audio=project.tracks[2].clips[1].audio;
    assert_eq!(audio.fade_in_ticks+audio.fade_out_ticks,1_000_000);
    project.validate().unwrap();
}

fn longer_audio_project(start: u64) -> ProjectManifest {
    let mut project=ProjectManifest::new("long-audio",120.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.assets.push(ProjectAsset {id:"music".into(),kind:AssetKind::Audio,display_name:Some("Four minutes".into()),is_element:false,generated:false,relative_path:"music.wav".into(),duration_ticks:240_000_000,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"music".into(),timeline_start_ticks:start,as_element:false}).unwrap();
    project
}

#[test]
fn imported_audio_keeps_full_length_and_extends_from_its_placement() {
    for start in [0,30_000_000,120_000_000] {
        let project=longer_audio_project(start);
        let audio=project.tracks.iter().find(|t|t.kind==TrackKind::Audio).unwrap();
        assert_eq!(audio.clips[0].duration_ticks,240_000_000);
        assert_eq!(audio.clips[0].timeline_start_ticks,start);
        assert_eq!(project.duration_ticks,start+240_000_000);
        assert_eq!(project.tracks[0].clips[0].duration_ticks,120_000_000);
        assert_eq!(project.assets.iter().find(|a|a.id=="music").unwrap().duration_ticks,240_000_000);
        assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"reopened").unwrap(),project);
    }
}

#[test]
fn explicit_audio_trim_preserves_sources_and_stays_trimmed_when_video_is_appended() {
    let mut project=longer_audio_project(30_000_000);
    let clip_id=project.tracks[1].clips[0].id.clone();
    project.tracks[1].clips[0].audio.fade_in_ticks=180_000_000;
    project.tracks[1].clips[0].audio.fade_out_ticks=60_000_000;
    let before=project.clone();
    let operation=EditOperation::TrimAudioToVideoEnd {clip_id:clip_id.clone()};
    let operation:EditOperation=serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.duration_ticks,120_000_000);
    let clip=&project.tracks[1].clips[0];
    assert_eq!(clip.duration_ticks,90_000_000);
    assert_eq!(clip.source_duration_ticks(),90_000_000);
    assert_eq!((clip.audio.fade_in_ticks,clip.audio.fade_out_ticks),(67_500_000,22_500_000));
    assert_eq!(project.assets,before.assets);
    project.apply_edit(EditOperation::AppendAssetToVideoTrack{asset_id:"asset-screen".into()}).unwrap();
    assert_eq!(project.duration_ticks,240_000_000);
    assert_eq!(project.tracks[1].clips[0].duration_ticks,90_000_000);
    // Repeating the action must never extend a deliberately trimmed clip.
    project.apply_edit(EditOperation::TrimAudioToVideoEnd {clip_id}).unwrap();
    assert_eq!(project.tracks[1].clips[0].duration_ticks,90_000_000);
    assert_eq!(before.tracks[1].clips[0].duration_ticks,240_000_000);
}

#[test]
fn appending_shorter_video_does_not_cut_off_an_audio_tail() {
    let mut project=longer_audio_project(30_000_000);
    project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"asset-screen".into()}).unwrap();
    assert_eq!(project.duration_ticks,270_000_000);
    assert_eq!(project.tracks[1].clips[0].duration_ticks,240_000_000);
}

#[test]
fn audio_trim_rejects_invalid_targets_without_mutation() {
    let project=longer_audio_project(120_000_000);
    for id in ["missing","clip-screen",project.tracks[1].clips[0].id.as_str()] {
        let mut edited=project.clone();
        assert!(edited.apply_edit(EditOperation::TrimAudioToVideoEnd {clip_id:id.into()}).is_err());
        assert_eq!(edited,project);
    }
    let mut edited=project.clone();
    assert!(edited.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"music".into(),timeline_start_ticks:u64::MAX,as_element:false}).is_err());
    assert_eq!(edited,project);
}

#[test]
fn duplicate_element_preserves_design_timing_and_visuals_without_touching_sources() {
    let mut project = element_lane_move_project();
    project.tracks[1].clips[0].visual.position_x_milli = 80;
    project.tracks[1].clips[0].visual.scale_milli = 2500;
    let source = project.tracks[1].clips[0].clone();
    let before = project.clone();
    let operation = EditOperation::DuplicateElement { clip_id: source.id.clone() };
    let decoded: EditOperation = serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(decoded).unwrap();
    let copy = &project.tracks.last().unwrap().clips[0];
    assert_ne!(copy.id, source.id);
    let mut expected = source.clone();
    expected.id = copy.id.clone();
    assert_eq!(copy, &expected);
    assert_eq!(project.assets, before.assets);
    assert_eq!(project.element_designs, before.element_designs);
    assert_eq!(project.duration_ticks, before.duration_ticks);
    assert_eq!(&project.tracks[..before.tracks.len()], before.tracks.as_slice());
    project.apply_edit(EditOperation::DuplicateElement { clip_id: source.id }).unwrap();
    project.validate().unwrap();
    let valid = project.clone();
    assert!(project.apply_edit(EditOperation::DuplicateElement { clip_id: "clip-screen".into() }).is_err());
    assert_eq!(project, valid);
    assert!(project.apply_edit(EditOperation::DuplicateElement { clip_id: "missing".into() }).is_err());
    assert_eq!(project, valid);
}

fn element_lane_move_project() -> ProjectManifest {
    let mut project = ProjectManifest::new("element-lane-move", 12.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: "element".into(), kind: AssetKind::Image, display_name: Some("Text".into()),
        is_element: true, generated: true, relative_path: "text.svg".into(),
        duration_ticks: project.duration_ticks, waveform: None,
    });
    for start in [0, 6_000_000, 0] {
        project.apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: "element".into(), timeline_start_ticks: start, as_element: true,
        }).unwrap();
    }
    project
}

#[test]
fn element_lane_move_accepts_exact_gap_and_preserves_clip_and_sources() {
    let mut project = element_lane_move_project();
    let target = project.tracks[1].id.clone();
    let mut original = project.tracks[2].clips[0].clone();
    original.visual.opacity_milli = 700;
    original.visual.rotation_milli_degrees = 25_000;
    project.tracks[2].clips[0] = original.clone();
    let before = project.clone();
    let operation = EditOperation::MoveElementToTrack {
        clip_id: original.id.clone(), track_id: target.clone(), timeline_start_ticks: 3_000_000,
    };
    let operation: EditOperation = serde_json::from_slice(&serde_json::to_vec(&operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.tracks.len(), 2, "empty source lane is retired");
    let moved = &project.tracks[1].clips[1];
    original.timeline_start_ticks = 3_000_000;
    assert_eq!(moved, &original);
    assert_eq!(project.assets, before.assets);
    assert_eq!(project.duration_ticks, before.duration_ticks);
    assert_eq!(project.tracks[0], before.tracks[0]);
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(), "reopened").unwrap(), project);
    // The native undo/redo history stores whole manifests, including removed lanes.
    assert_eq!(before.tracks.len(), 3);
    before.validate().unwrap();
}

#[test]
fn element_lane_move_rejects_overlap_wrong_kind_and_invalid_bounds_transactionally() {
    let original = element_lane_move_project();
    let clip_id = original.tracks[2].clips[0].id.clone();
    let target = original.tracks[1].id.clone();
    for (track_id, start) in [
        (target.clone(), 1), (target.clone(), 2_999_999),
        (target.clone(), 3_000_001), (target.clone(), 10_000_000),
        (target.clone(), u64::MAX), ("missing".into(), 0),
        (original.tracks[0].id.clone(), 3_000_000),
    ] {
        let mut project = original.clone();
        assert!(project.apply_edit(EditOperation::MoveElementToTrack {
            clip_id: clip_id.clone(), track_id, timeline_start_ticks: start,
        }).is_err());
        assert_eq!(project, original);
    }
    assert!(original.validate_element_track_move("clip-screen", &target, 0).is_err());
    assert!(original.validate_element_track_move("missing", &target, 0).is_err());
}

#[test]
fn element_lane_move_preserves_timing_and_does_not_overlap_itself() {
    let mut project = element_lane_move_project();
    let source = project.tracks[2].id.clone();
    let clip = project.tracks[2].clips[0].clone();
    project.apply_edit(EditOperation::MoveElementToTrack {
        clip_id: clip.id.clone(), track_id: source.clone(), timeline_start_ticks: 0,
    }).unwrap();
    assert_eq!(project.tracks[2].clips[0], clip);
    project.apply_edit(EditOperation::MoveElementToTrack {
        clip_id: clip.id.clone(), track_id: source, timeline_start_ticks: 3_000_000,
    }).unwrap();
    let before = project.tracks[2].clips[0].clone();
    project.apply_edit(EditOperation::MoveElementToTrack {
        clip_id: clip.id, track_id: project.tracks[1].id.clone(), timeline_start_ticks: before.timeline_start_ticks,
    }).unwrap();
    assert_eq!(project.tracks[1].clips[1], before);
    assert!(project.validate_element_track_move(&before.id, &project.tracks[1].id, 9_000_000).is_ok());
}

#[test]
fn deleting_elements_retires_only_empty_element_lanes() {
    let mut project = ProjectManifest::new("retire-element-lanes", 10.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "mic.wav");
    project.assets.push(ProjectAsset {
        id: "text".into(), kind: AssetKind::Image, display_name: None,
        is_element: true, generated: true, relative_path: "text.svg".into(),
        duration_ticks: project.duration_ticks, waveform: None,
    });
    for start in [0, 0, 4_000_000] {
        project.apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: "text".into(), timeline_start_ticks: start, as_element: true,
        }).unwrap();
    }
    let before_delete = project.clone();
    let element_ids = project.tracks.iter()
        .filter(|track| track.kind == TrackKind::Stickers)
        .flat_map(|track| &track.clips).map(|clip| clip.id.clone()).collect::<Vec<_>>();
    assert_eq!(project.tracks.len(), 4);
    project.apply_edit(EditOperation::DeleteClip { clip_id: element_ids[0].clone() }).unwrap();
    assert_eq!(project.tracks.len(), 4, "a lane with another clip must remain");
    project.apply_edit(EditOperation::DeleteClip { clip_id: element_ids[1].clone() }).unwrap();
    assert_eq!(project.tracks.len(), 3);
    project.apply_edit(EditOperation::DeleteClip { clip_id: element_ids[2].clone() }).unwrap();
    assert_eq!(project.tracks.len(), 2);
    assert!(project.tracks.iter().all(|track| track.kind != TrackKind::Stickers));
    assert_eq!(project.assets, before_delete.assets, "source assets remain available to undo");
    project.apply_edit(EditOperation::DeleteClip { clip_id: "clip-microphone".into() }).unwrap();
    assert!(project.tracks.iter().any(|track| track.kind == TrackKind::Microphone && track.clips.is_empty()));
    let mut range_deleted = before_delete.clone();
    range_deleted.apply_edit(EditOperation::DeleteRange { start_ticks: 0, end_ticks: 7_000_000 }).unwrap();
    assert!(range_deleted.tracks.iter().all(|track| track.kind != TrackKind::Stickers));
    // History snapshots still contain their original tracks and clips.
    assert_eq!(before_delete.tracks.len(), 4);
    before_delete.validate().unwrap();
}

#[test]
fn elements_get_short_duration_and_independent_overlapping_layers() {
    let mut project=ProjectManifest::new("layers",20.0,30);
    for id in ["text","shape"] {
        project.assets.push(ProjectAsset{id:id.into(),kind:AssetKind::Image,display_name:Some(id.into()),is_element:true,generated:true,relative_path:format!("{id}.svg"),duration_ticks:project.duration_ticks,waveform:None});
        project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:id.into(),timeline_start_ticks:2_000_000,as_element:true}).unwrap();
    }
    let layers=project.tracks.iter().filter(|track|track.kind==TrackKind::Stickers).collect::<Vec<_>>();
    assert_eq!(layers.len(),2);
    assert!(layers.iter().all(|track|track.clips[0].duration_ticks==3_000_000 && track.clips[0].timeline_start_ticks==2_000_000));
    project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"text".into(),timeline_start_ticks:19_000_000,as_element:true}).unwrap();
    assert!(project.tracks.iter().flat_map(|track|&track.clips).any(|clip|clip.timeline_start_ticks==19_000_000 && clip.duration_ticks==1_000_000));
    project.tracks[0].clips[0].visual.scale_milli=50_000;
    project.validate().unwrap();
}

#[test]
fn editable_element_design_survives_save_and_rejects_invalid_metadata() {
    let mut project = ProjectManifest::new("font-and-shape", 3.0, 30);
    project.assets.push(ProjectAsset {
        id:"shape-asset".into(), kind:AssetKind::Image, display_name:Some("Rectangle".into()),
        is_element:true, generated:true, relative_path:"assets/rectangle.png".into(),
        duration_ticks:project.duration_ticks, waveform:None,
    });
    project.element_designs.insert("shape-asset".into(), ElementDesign {
        kind:"rectangle".into(), text:Some("Hello".into()), font_family:"Arial".into(), text_size_percent:100, text_style:Default::default(), bounds:None,
    });
    project.validate().unwrap();
    let decoded: ProjectManifest = serde_json::from_slice(&serde_json::to_vec(&project).unwrap()).unwrap();
    assert_eq!(decoded.element_designs, project.element_designs);
    let mut edited = decoded.clone();
    edited.element_designs.get_mut("shape-asset").unwrap().text = Some("New text".into());
    assert_eq!(decoded.element_designs["shape-asset"].text.as_deref(), Some("Hello"));
    edited.element_designs.get_mut("shape-asset").unwrap().text = Some("x".repeat(81));
    assert!(matches!(edited.validate(), Err(ProjectValidationError::InvalidElementDesign)));
}

#[test]
fn ordered_batch_rolls_back_all_changes_if_its_last_operation_fails() {
    let mut project = ProjectManifest::new("batch", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let original = project.clone();
    assert!(project.apply_edits(&[
        EditOperation::SetVideoAdjustment { property: VideoAdjustmentProperty::Brightness, value: 20 },
        EditOperation::SetTrackSpeed { track_id: "missing".into(), speed_milli: 2000 },
    ]).is_err());
    assert_eq!(project, original);
}

#[test]
fn batch_matches_manual_edits_and_preserves_recording_sidecar_clock() {
    let mut project = ProjectManifest::new("batch-clock", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "mic.wav");
    let operations = [
        EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 2_000_000 },
        EditOperation::SetTrackSpeed { track_id: "track-screen".into(), speed_milli: 2000 },
        EditOperation::SetVideoAdjustment { property: VideoAdjustmentProperty::Contrast, value: 15 },
    ];
    let mut manual = project.clone();
    for operation in &operations { manual.apply_edit(operation.clone()).unwrap(); }
    project.apply_edits(&operations).unwrap();
    assert_eq!(project, manual);
    assert_eq!(project.tracks[0].clips[0].speed_milli, 2000);
    assert_eq!(project.tracks[1].clips[0].speed_milli, 2000);
    let before = project.clone();
    project.apply_edits(&[]).unwrap();
    assert_eq!(project, before);
}

#[test]
fn imported_sound_uses_its_video_clip_clock_through_split_move_speed_and_mute() {
    let mut project = ProjectManifest::new("linked-import-sound", 3.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset { id: "import".into(), kind: AssetKind::Video, display_name: Some("demo.mp4".into()),
        is_element: false, generated: false, relative_path: "assets/demo.mp4".into(), duration_ticks: 2_000_000, waveform: None });
    project.register_imported_video_audio("import", None);
    project.register_imported_video_audio("import", None);
    assert_eq!(project.assets.iter().filter(|asset| asset.kind == AssetKind::Audio).count(), 1);
    project.apply_edit(EditOperation::AppendAssetToVideoTrack { asset_id: "import".into() }).unwrap();
    let clip = project.tracks[0].clips[1].id.clone();
    project.apply_edit(EditOperation::Split { clip_id: clip, timeline_ticks: 4_000_000 }).unwrap();
    project.apply_edit(EditOperation::SetTrackSpeed { track_id: "track-screen".into(), speed_milli: 2000 }).unwrap();
    let linked = project.audio_clips();
    assert_eq!(linked.len(), 2);
    assert_eq!(linked[0].1.timeline_start_ticks, 1_500_000);
    assert_eq!(linked[1].1.source_start_ticks, 1_000_000);
    assert_eq!(linked[1].1.duration_ticks, 500_000);
    let last = linked[1].1.id.clone();
    project.apply_edit(EditOperation::Move { clip_id: last.clone(), delta_ticks: -2_000_000 }).unwrap();
    project.apply_edit(EditOperation::SetAudio { clip_id: last.clone(), gain_milli: 2000, muted: true }).unwrap();
    let moved = project.audio_clips().into_iter().find(|(_, clip, _)| clip.id == last).unwrap();
    assert_eq!(moved.1.timeline_start_ticks, 0);
    assert_eq!(moved.1.source_start_ticks, 1_000_000);
    assert!(moved.1.audio.muted);
    assert_eq!(moved.1.audio.gain_milli, 2000);
    let bytes = serde_json::to_vec(&project).unwrap();
    assert_eq!(decode_manifest(&bytes, "unused").unwrap(), project);
}

#[test]
fn video_adjustments_round_trip_reset_and_reject_invalid_edits() {
    let mut project = ProjectManifest::new("adjustments", 3.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let tracks = project.tracks.clone();
    for (property, _) in VideoAdjustmentProperty::ALL {
        project.apply_edit(EditOperation::SetVideoAdjustment { property, value: 50 }).unwrap();
    }
    assert_eq!(project.tracks, tracks);
    let encoded = serde_json::to_vec(&project).unwrap();
    assert_eq!(decode_manifest(&encoded, "unused").unwrap(), project);
    let before = project.clone();
    assert!(project.apply_edit(EditOperation::SetVideoAdjustment { property: VideoAdjustmentProperty::Exposure, value: 101 }).is_err());
    assert_eq!(project, before);
    project.apply_edit(EditOperation::ResetVideoAdjustments).unwrap();
    assert!(project.video_adjustments.neutral());
    // Existing recordings without this field must retain their original look.
    let mut old = serde_json::to_value(&project).unwrap();
    old.as_object_mut().unwrap().remove("video_adjustments");
    old["schema_version"] = serde_json::json!(13);
    assert!(decode_manifest(&serde_json::to_vec(&old).unwrap(), "unused").unwrap().video_adjustments.neutral());
}

#[test]
fn independent_canvas_controls_preserve_each_other_and_unrelated_settings() {
    let mut project = ProjectManifest::new("independent-canvas", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "mic.wav");
    let tracks = project.tracks.clone();
    for operation in [
        EditOperation::PatchOutputCanvas { aspect: None, background_rgb: None, padding_percent: Some(12) },
        EditOperation::PatchOutputCanvas { aspect: Some(OutputAspect::Portrait), background_rgb: None, padding_percent: None },
        EditOperation::PatchOutputCanvas { aspect: None, background_rgb: Some(0x123456), padding_percent: None },
        EditOperation::PatchOutputCanvas { aspect: None, background_rgb: None, padding_percent: Some(8) },
    ] {
        // Exercise the same serialized IPC representation as editor controls.
        let json = serde_json::to_string(&operation).unwrap();
        project.apply_edit(serde_json::from_str(&json).unwrap()).unwrap();
    }
    assert_eq!(project.output_canvas, OutputCanvas {
        aspect: OutputAspect::Portrait, background_rgb: 0x123456, padding_percent: 8,
        ..OutputCanvas::default()
    });
    assert_eq!(project.tracks, tracks);
    let before = project.clone();
    assert!(project.apply_edit(EditOperation::PatchOutputCanvas {
        aspect: Some(OutputAspect::Wide), background_rgb: None, padding_percent: Some(21),
    }).is_err());
    assert_eq!(project, before);
}

#[test]
fn independent_element_controls_do_not_restore_stale_sibling_values() {
    let mut project = ProjectManifest::new("independent-element", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("element"), kind: AssetKind::Image,
        display_name: Some(String::from("image.png")), is_element: true, generated: false,
        relative_path: String::from("assets/image.png"), duration_ticks: 0, waveform: None,
    });
    project.apply_edit(EditOperation::AddAssetToTimeline {
        asset_id: String::from("element"), timeline_start_ticks: 0, as_element: true,
    }).unwrap();
    let clip = &project.tracks.iter().find(|track| track.kind == TrackKind::Stickers).unwrap().clips[0];
    let clip_id = clip.id.clone();
    let original = clip.visual;
    let mut moved = original;
    moved.position_x_milli = 250;
    let mut faded = original;
    faded.opacity_milli = 600;
    let mut animated = original;
    animated.entrance_animation = ElementAnimation::Fade;
    for next in [moved, faded, animated] {
        let operation = EditOperation::PatchElementVisual {
            clip_id: clip_id.clone(), patch: ElementVisualPatch::between(original, next),
        };
        let json = serde_json::to_string(&operation).unwrap();
        project.apply_edit(serde_json::from_str(&json).unwrap()).unwrap();
    }
    let visual = project.tracks.iter().find(|track| track.kind == TrackKind::Stickers).unwrap().clips[0].visual;
    assert_eq!(visual.position_x_milli, 250);
    assert_eq!(visual.opacity_milli, 600);
    assert_eq!(visual.entrance_animation, ElementAnimation::Fade);
    let before = project.clone();
    assert!(project.apply_edit(EditOperation::PatchElementVisual {
        clip_id, patch: ElementVisualPatch { scale_milli: Some(0), ..Default::default() },
    }).is_err());
    assert_eq!(project, before);
}

#[test]
fn independent_audio_fade_controls_preserve_volume_and_each_other() {
    let mut project = ProjectManifest::new("independent-audio", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: String::from("music"), kind: AssetKind::Audio,
        display_name: Some(String::from("music.wav")), is_element: false, generated: false,
        relative_path: String::from("assets/music.wav"), duration_ticks: 5_000_000, waveform: None,
    });
    project.apply_edit(EditOperation::AddAssetToTimeline {
        asset_id: String::from("music"), timeline_start_ticks: 0, as_element: false,
    }).unwrap();
    let clip_id = project.tracks.iter().find(|track| track.kind == TrackKind::Audio).unwrap().clips[0].id.clone();
    project.apply_edit(EditOperation::SetAudio { clip_id: clip_id.clone(), gain_milli: 750, muted: false }).unwrap();
    for (fade_in_ticks, fade_out_ticks) in [(Some(1_000_000), None), (None, Some(2_000_000))] {
        project.apply_edit(EditOperation::PatchAudioFades { clip_id: clip_id.clone(), fade_in_ticks, fade_out_ticks }).unwrap();
    }
    let audio = project.tracks.iter().find(|track| track.kind == TrackKind::Audio).unwrap().clips[0].audio;
    assert_eq!(audio.gain_milli, 750);
    assert_eq!(audio.fade_in_ticks, 1_000_000);
    assert_eq!(audio.fade_out_ticks, 2_000_000);
    let before = project.clone();
    assert!(project.apply_edit(EditOperation::PatchAudioFades { clip_id, fade_in_ticks: Some(4_000_000), fade_out_ticks: None }).is_err());
    assert_eq!(project, before);
}

#[test]
fn recorded_camera_movements_and_visibility_survive_splits_speed_and_cuts() {
    let mut project = ProjectManifest::new("moving-camera", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Camera, "camera.mp4");
    let left = CompositionRect {
        x_milli: 100,
        y_milli: 100,
        width_milli: 200,
        height_milli: 200,
    };
    let right = CompositionRect {
        x_milli: 700,
        width_milli: 160,
        height_milli: 506,
        ..left
    };
    let mut first = project.tracks[1].clips[0].clone();
    first.duration_ticks = 1_000_000;
    first.visual.composition = Some(left);
    first.visual.mask = VisualMask::Circle;
    let mut second = first.clone();
    second.id = String::from("camera-right");
    second.timeline_start_ticks = 2_000_000;
    second.source_start_ticks = 2_000_000;
    second.duration_ticks = 2_000_000;
    second.visual.composition = Some(right);
    second.visual.mask = VisualMask::None;
    project.tracks[1].clips = vec![first, second];
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 500_000,
        })
        .unwrap();
    assert_eq!(project.tracks[1].clips.len(), 3);
    assert_eq!(project.tracks[1].clips[2].visual.composition, Some(right));
    project
        .apply_edit(EditOperation::SetTrackSpeed {
            track_id: String::from("track-screen"),
            speed_milli: 2_000,
        })
        .unwrap();
    let camera = &project.tracks[1].clips;
    assert_eq!(camera[2].timeline_start_ticks, 1_000_000);
    assert_eq!(camera[2].duration_ticks, 1_000_000);
    assert_eq!(camera[2].source_start_ticks, 2_000_000);
    assert_eq!(camera[2].visual.composition, Some(right));
    assert_eq!(camera[0].visual.mask, VisualMask::Circle);
    assert_eq!(camera[2].visual.mask, VisualMask::None);
    // The one-second source interval with camera off remains a gap at 2x.
    assert_eq!(
        camera[1].timeline_start_ticks + camera[1].duration_ticks,
        500_000
    );
    let mut reordered = project.clone();
    let first_screen = reordered.tracks[0].clips[0].id.clone();
    reordered
        .apply_edit(EditOperation::Move {
            clip_id: first_screen,
            delta_ticks: 2_000_000,
        })
        .unwrap();
    assert_eq!(reordered.tracks[1].clips[1].visual.composition, Some(right));
    assert_eq!(reordered.tracks[1].clips[1].timeline_start_ticks, 1_000_000);
    assert_eq!(reordered.tracks[1].clips[2].visual.composition, Some(left));
    assert_eq!(reordered.tracks[1].clips[2].source_start_ticks, 0);
    assert_eq!(reordered.tracks[1].clips[2].timeline_start_ticks, 2_000_000);
    assert_eq!(reordered.tracks[1].clips[2].visual.mask, VisualMask::Circle);
    reordered.validate().unwrap();
    let first_screen = project.tracks[0].clips[0].id.clone();
    project
        .apply_edit(EditOperation::DeleteClip {
            clip_id: first_screen,
        })
        .unwrap();
    assert_eq!(project.tracks[1].clips.len(), 2);
    assert_eq!(project.tracks[1].clips[1].timeline_start_ticks, 750_000);
    assert_eq!(project.tracks[1].clips[1].visual.composition, Some(right));
    assert_eq!(project.tracks[1].clips[1].visual.mask, VisualMask::None);
    project.validate().unwrap();
}

#[test]
fn output_canvas_dimensions_and_settings_are_bounded() {
    let mut project = ProjectManifest::new("canvas", 1.0, 30);
    project.add_recording_track(TrackKind::Screen, "source.mp4");
    for (aspect, expected) in [
        (OutputAspect::Source, (402, 226)),
        (OutputAspect::Wide, (402, 226)),
        (OutputAspect::Square, (400, 400)),
        (OutputAspect::Portrait, (400, 712)),
    ] {
        let canvas = OutputCanvas {
            aspect,
            padding_percent: 10,
            ..OutputCanvas::default()
        };
        assert_eq!(canvas.dimensions(320, 180), expected);
        let (width, height) = canvas.content_bounds(expected.0, expected.1);
        assert!(width < expected.0 && height < expected.1);
        assert!(width % 2 == 0 && height % 2 == 0);
        assert!(width >= 320 && height >= 180);
        project
            .apply_edit(EditOperation::SetOutputCanvas { canvas })
            .unwrap();
    }
    let old_canvas = project.output_canvas;
    assert!(
        project
            .apply_edit(EditOperation::SetOutputCanvas {
                canvas: OutputCanvas {
                    padding_percent: 21,
                    ..old_canvas
                },
            })
            .is_err()
    );
    assert_eq!(project.output_canvas, old_canvas);
}

#[test]
fn canvas_preserves_source_detail_for_every_shape_and_padding() {
    for (width, height) in [(1920, 1080), (1080, 1920), (1366, 768), (640, 640), (2, 2)] {
        for aspect in [OutputAspect::Source, OutputAspect::Wide, OutputAspect::Square, OutputAspect::Portrait] {
            for padding_percent in 0..=20 {
                let canvas = OutputCanvas { aspect, padding_percent, ..OutputCanvas::default() };
                let (cw, ch) = canvas.dimensions(width, height);
                let (available_width, available_height) = canvas.content_bounds(cw, ch);
                assert!(available_width >= width && available_height >= height,
                    "{width}x{height} {aspect:?} padding={padding_percent}: {cw}x{ch}");
                assert_eq!((cw % 2, ch % 2), (0, 0));
            }
        }
    }
    let portrait = OutputCanvas { aspect: OutputAspect::Portrait, ..OutputCanvas::default() };
    assert_eq!(portrait.dimensions(1920, 1080), (1920, 3414));
    assert_eq!(OutputCanvas::default().dimensions(1920, 1080), (1920, 1080));
}

#[test]
fn older_projects_keep_source_canvas_and_captions_off() {
    let mut project = ProjectManifest::new("legacy", 1.0, 30);
    project.add_recording_track(TrackKind::Screen, "source.mp4");
    let mut json = serde_json::to_value(&project).unwrap();
    let object = json.as_object_mut().unwrap();
    object.remove("output_canvas");
    object.remove("captions_enabled");
    for track in object.get_mut("tracks").unwrap().as_array_mut().unwrap() {
        for clip in track.get_mut("clips").unwrap().as_array_mut().unwrap() {
            clip.as_object_mut().unwrap().remove("speed_milli");
            clip.as_object_mut()
                .unwrap()
                .remove("source_duration_ticks");
        }
    }
    let loaded: ProjectManifest = serde_json::from_value(json).unwrap();
    assert_eq!(loaded.output_canvas, OutputCanvas::default());
    assert!(!loaded.captions_enabled);
    assert_eq!(loaded.tracks[0].clips[0].speed_milli, 1_000);
    assert_eq!(loaded.tracks[0].clips[0].source_duration_ticks(), 1_000_000);
    assert!(loaded.validate().is_ok());
}

#[test]
fn speeding_one_split_clip_ripples_the_rest_and_keeps_source_mapping() {
    let mut project = ProjectManifest::new("speed", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "source.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetClipSpeed {
            clip_id: String::from("clip-screen"),
            speed_milli: 2_000,
        })
        .unwrap();
    let screen = &project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .unwrap()
        .clips;
    assert_eq!(screen[0].duration_ticks, 1_000_000);
    assert_eq!(screen[0].source_duration_ticks(), 2_000_000);
    assert_eq!(screen[1].timeline_start_ticks, 1_000_000);
    assert_eq!(screen[1].speed_milli, 1_000);
    assert_eq!(project.duration_ticks, 3_000_000);
    assert_eq!(
        project
            .recording_source_time_at(500_000)
            .unwrap()
            .source_ticks,
        1_000_000
    );
    assert_eq!(
        project
            .recording_source_time_at(1_500_000)
            .unwrap()
            .source_ticks,
        2_500_000
    );
    let mic = &project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Microphone)
        .unwrap()
        .clips;
    assert_eq!(mic[0].duration_ticks, 1_000_000);
    assert_eq!(mic[0].source_duration_ticks(), 2_000_000);
    assert_eq!(mic[1].timeline_start_ticks, 1_000_000);
    assert!(project.validate().is_ok());
    project
        .apply_edit(EditOperation::SetClipSpeed {
            clip_id: String::from("clip-screen"),
            speed_milli: 1_000,
        })
        .unwrap();
    assert_eq!(project.duration_ticks, 4_000_000);
    let restored_screen = &project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .unwrap()
        .clips;
    assert_eq!(restored_screen[0].duration_ticks, 2_000_000);
    assert_eq!(restored_screen[1].timeline_start_ticks, 2_000_000);
}

#[test]
fn changing_video_track_speed_retains_all_split_source_ranges_and_sidecars() {
    let mut project = ProjectManifest::new("track-speed", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "source.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    let track_id = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .unwrap()
        .id
        .clone();
    for (speed_milli, expected_clip_duration) in
        [(2_000, 1_000_000), (500, 4_000_000), (1_000, 2_000_000)]
    {
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: track_id.clone(),
                speed_milli,
            })
            .unwrap();
        let screen = &project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
            .unwrap()
            .clips;
        assert_eq!(screen.len(), 2);
        assert!(screen.iter().all(|clip| {
            clip.duration_ticks == expected_clip_duration
                && clip.source_duration_ticks() == 2_000_000
                && clip.speed_milli == speed_milli
        }));
        assert_eq!(screen[1].timeline_start_ticks, expected_clip_duration);
        assert_eq!(project.duration_ticks, expected_clip_duration * 2);
        let microphone = &project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Microphone)
            .unwrap()
            .clips;
        assert_eq!(microphone.len(), 2);
        assert_eq!(microphone[1].timeline_start_ticks, expected_clip_duration);
        assert!(
            microphone
                .iter()
                .all(|clip| clip.speed_milli == speed_milli)
        );
        assert!(project.validate().is_ok());
    }
}

#[test]
fn sped_clip_keeps_recorded_pointer_on_source_clock_after_cut() {
    let mut project = ProjectManifest::new("speed-pointer", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "source.mp4");
    project.interactions.push(InteractionEvent {
        at_ticks: 1_500_000,
        kind: InteractionKind::Click,
        x: 5_000,
        y: 5_000,
        cursor: CursorAppearance::Arrow,
    });
    project
        .apply_edit(EditOperation::Split {
            clip_id: String::from("clip-screen"),
            timeline_ticks: 2_000_000,
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetClipSpeed {
            clip_id: String::from("clip-screen"),
            speed_milli: 2_000,
        })
        .unwrap();
    assert!(
        project
            .timeline_recording_interactions()
            .iter()
            .any(|event| { event.kind == InteractionKind::Click && event.at_ticks == 750_000 })
    );
    project
        .apply_edit(EditOperation::DeleteRange {
            start_ticks: 100_000,
            end_ticks: 200_000,
        })
        .unwrap();
    assert_eq!(project.interactions[0].at_ticks, 1_500_000);
    assert!(
        project
            .timeline_recording_interactions()
            .iter()
            .any(|event| { event.kind == InteractionKind::Click && event.at_ticks == 650_000 })
    );
    assert!(project.validate().is_ok());
}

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
            linked_media: true,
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
fn deleting_a_marked_range_keeps_screen_audio_and_captions_in_sync() {
    let mut project = ProjectManifest::new("recording-1", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "microphone.wav");
    add_test_transcript(&mut project);
    project.captions_enabled = true;

    project
        .apply_edit(EditOperation::DeleteRange {
            start_ticks: 1_000_000,
            end_ticks: 2_000_000,
        })
        .unwrap();

    assert_eq!(project.duration_ticks, 3_000_000);
    assert!(project.captions_enabled);
    for track in &project.tracks {
        assert_eq!(track.clips.len(), 2);
        assert_eq!(track.clips[1].timeline_start_ticks, 1_000_000);
        assert_eq!(track.clips[1].source_start_ticks, 2_000_000);
    }
    assert_eq!(project.transcripts[0].segments[0].text(), "world");
    assert_eq!(project.transcripts[0].segments[0].start_ticks, 1_000_000);
    assert!(project.validate().is_ok());
    assert!(
        project
            .apply_edit(EditOperation::DeleteRange {
                start_ticks: 0,
                end_ticks: 4_000_000,
            })
            .is_err()
    );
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
            transition: Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,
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
#[test]
fn manual_caption_deletion_does_not_cut_video() {
    let mut project = ProjectManifest::new("manual-caption", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::AddCaption {
            start_ticks: 1_000_000,
            end_ticks: 3_000_000,
            text: String::from("Hello world"),
        })
        .unwrap();
    assert!(project.captions_enabled);
    assert_eq!(project.transcripts[0].segments[0].text(), "Hello world");
    assert!(!project.transcripts[0].segments[0].linked_media);
    let word_id = project.transcripts[0].segments[0].words[0].id.clone();
    project
        .apply_edit(EditOperation::DeleteTranscriptWords {
            transcript_id: String::from("manual-captions"),
            word_ids: vec![word_id],
        })
        .unwrap();
    assert_eq!(project.duration_ticks, 5_000_000);
    assert_eq!(project.transcripts[0].segments[0].text(), "world");
    project
        .apply_edit(EditOperation::RemoveCaption {
            segment_id: project.transcripts[0].segments[0].id.clone(),
        })
        .unwrap();
    assert!(!project.captions_enabled);
    assert!(project.transcripts.is_empty());
}

#[test]
fn manual_caption_rejects_overlapping_times_without_mutating_project() {
    let mut project = ProjectManifest::new("manual-caption-overlap", 5.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project
        .apply_edit(EditOperation::AddCaption {
            start_ticks: 1_000_000,
            end_ticks: 2_000_000,
            text: String::from("First"),
        })
        .unwrap();
    let original = project.clone();
    assert!(
        project
            .apply_edit(EditOperation::AddCaption {
                start_ticks: 1_500_000,
                end_ticks: 2_500_000,
                text: String::from("Overlap"),
            })
            .is_err()
    );
    assert_eq!(project, original);
}
#[test]
fn cursor_size_defaults_migrates_and_roundtrips_without_losing_recording_data() {
    let mut project = ProjectManifest::new("cursor", 10.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    let mut legacy = serde_json::to_value(&project).unwrap();
    legacy["schema_version"] = serde_json::json!(15);
    legacy.as_object_mut().unwrap().remove("cursor_size_percent");
    let migrated = decode_manifest(&serde_json::to_vec(&legacy).unwrap(), "cursor").unwrap();
    assert_eq!(migrated, project);
    for percent in [50, 100, 150, 200] {
        project.cursor_size_percent = percent;
        assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(), "cursor").unwrap(), project);
    }
    for percent in [0, 49, 201, u16::MAX] {
        project.cursor_size_percent = percent;
        assert!(project.validate().is_err());
    }
    assert_eq!(cursor_size_scale(50), 0.5);
    assert_eq!(cursor_size_scale(100), 1.0);
    assert_eq!(cursor_size_scale(200), 2.0);
}
#[test]
fn individual_clip_speed_changes_only_that_speed_and_keeps_linked_audio_aligned() {
    let mut project = ProjectManifest::new("individual-speed", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::SystemAudio, "system-audio.wav");
    let original_assets = project.assets.clone();
    project.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 2_000_000 }).unwrap();
    let second = project.tracks[0].clips[1].id.clone();
    project.apply_edit(EditOperation::SetClipSpeed { clip_id: second, speed_milli: 2000 }).unwrap();
    assert_eq!(project.duration_ticks, 3_000_000);
    assert_eq!(project.assets, original_assets);
    for track in &project.tracks {
        assert_eq!(track.clips[0].speed_milli, 1000);
        assert_eq!(track.clips[0].duration_ticks, 2_000_000);
        assert_eq!(track.clips[1].speed_milli, 2000);
        assert_eq!(track.clips[1].duration_ticks, 1_000_000);
        assert_eq!(track.clips[1].timeline_start_ticks, 2_000_000);
        assert_eq!(track.clips[1].source_start_ticks, 2_000_000);
    }
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(), "reopened").unwrap(), project);
}

#[test]
fn element_text_style_defaults_and_limits() {
    let design: ElementDesign=serde_json::from_str(r#"{"kind":"text","text":"Hello","font_family":"Arial","text_size_percent":100}"#).unwrap();
    assert_eq!(design.text_style,ElementTextStyle::default());
    let mut style=design.text_style;
    assert!(style.is_valid());
    style.color_rgb=0x1000000; assert!(!style.is_valid());style.color_rgb=0x123456;
    style.font_size=0;assert!(!style.is_valid());style.font_size=24;
    style.alignment="invented".into();assert!(!style.is_valid());style.alignment="left".into();
    style.letter_spacing=31;assert!(!style.is_valid());style.letter_spacing=2;
    assert!(style.is_valid());
    assert_eq!(serde_json::from_str::<ElementTextStyle>(&serde_json::to_string(&style).unwrap()).unwrap(),style);
}
#[test]
fn deleting_generated_voice_retires_only_the_last_reference() {
    let mut p=ProjectManifest::new("voice-delete",10.0,30);
    p.add_recording_track(TrackKind::Screen,"screen.mp4");
    let id="voice-11111111-1111-4111-8111-111111111111".to_string();
    let relative=format!("assets/imports/{id}.wav");
    p.assets.push(ProjectAsset{id:id.clone(),kind:AssetKind::Audio,display_name:Some("Voiceover".into()),is_element:false,generated:true,relative_path:relative.clone(),duration_ticks:1_000_000,waveform:None});
    p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:id.clone(),timeline_start_ticks:0,as_element:false}).unwrap();
    let clip=p.tracks.iter().flat_map(|t|&t.clips).find(|c|c.asset_id==id).unwrap().id.clone();
    p.apply_edit(EditOperation::DuplicateAudio{clip_id:clip.clone()}).unwrap();
    p.apply_edit(EditOperation::DeleteClip{clip_id:clip}).unwrap();
    assert!(p.assets.iter().any(|a|a.id==id));assert!(p.retired_voice_files.is_empty());
    let original=p.clone();
    let last=p.tracks.iter().flat_map(|t|&t.clips).find(|c|c.asset_id==id).unwrap().id.clone();
    p.apply_edit(EditOperation::DeleteClip{clip_id:last}).unwrap();
    assert!(!p.assets.iter().any(|a|a.id==id));assert_eq!(p.retired_voice_files,vec![relative]);
    assert!(original.assets.iter().any(|a|a.id==id),"Undo snapshot keeps the complete asset");
    assert_eq!(serde_json::from_slice::<ProjectManifest>(&serde_json::to_vec(&p).unwrap()).unwrap(),p);
}

#[test]
fn unused_imported_audio_and_derived_voice_sources_are_not_retired() {
    let mut p=ProjectManifest::new("voice-sources",10.0,30);
    p.add_recording_track(TrackKind::Screen,"screen.mp4");
    let mut a=ProjectAsset{id:"voice-source".into(),kind:AssetKind::Audio,display_name:Some("Voiceover".into()),is_element:false,generated:true,relative_path:"assets/imports/voice-source.wav".into(),duration_ticks:1_000_000,waveform:None};
    p.assets.push(a.clone());
    a.id="derived".into();a.relative_path="assets/imports/derived.wav".into();p.assets.push(a);
    p.original_audio_assets.insert("derived".into(),"voice-source".into());
    let imported=ProjectAsset{id:"voice-import".into(),kind:AssetKind::Audio,display_name:Some("My audio".into()),is_element:false,generated:false,relative_path:"assets/imports/voice-import.wav".into(),duration_ticks:1_000_000,waveform:None};
    p.assets.push(imported);let before=p.clone();p.retire_unused_voiceovers();assert_eq!(p,before);
}
