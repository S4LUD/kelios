use super::*;

fn fixture()->ProjectManifest {
    let mut project=ProjectManifest::new("speed-import",12.0,30);
    for kind in [TrackKind::Screen,TrackKind::Microphone,TrackKind::SystemAudio,TrackKind::Camera,TrackKind::Annotations] {
        project.add_recording_track(kind,format!("{}.{}",kind.stable_name(),if matches!(kind,TrackKind::Microphone|TrackKind::SystemAudio){"wav"}else if kind==TrackKind::Annotations{"json"}else{"mp4"}));
    }
    project
}
fn speed(project:&mut ProjectManifest,value:u16) {
    project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:value}).unwrap();
}
fn add(project:&mut ProjectManifest,id:&str,kind:AssetKind,source:u64,start:u64,element:bool)->String {
    project.assets.push(ProjectAsset {id:id.into(),kind,display_name:None,is_element:element,generated:false,
        relative_path:format!("{id}.{}",if kind==AssetKind::Audio{"wav"}else if kind==AssetKind::Video{"mp4"}else{"png"}),duration_ticks:source,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:id.into(),timeline_start_ticks:start,as_element:element}).unwrap();
    project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id==id).unwrap().id.clone()
}
fn clip<'a>(project:&'a ProjectManifest,id:&str)->&'a TimelineClip {
    project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap()
}

#[test]
fn added_audio_video_images_and_elements_inherit_speed_and_restore_to_natural_rate() {
    for rate in [250,500,1000,2000,3000] {
        let mut project=fixture();speed(&mut project,rate);
        let assets=project.assets.clone();
        let mut ids=Vec::new();
        for (id,kind,element) in [("audio",AssetKind::Audio,false),("video",AssetKind::Video,false),
            ("image",AssetKind::Image,false),("text-shape-image",AssetKind::Image,true)] {
            let id=add(&mut project,id,kind,3_000_000,0,element);
            assert_eq!(clip(&project,&id).duration_ticks,3_000_000*1000/u64::from(rate));
            assert_eq!(clip(&project,&id).source_duration_ticks(),3_000_000);
            assert_eq!(clip(&project,&id).speed_milli,rate);
            ids.push(id);
        }
        speed(&mut project,1000);
        for id in ids {assert_eq!(clip(&project,&id).duration_ticks,3_000_000);assert_eq!(clip(&project,&id).source_duration_ticks(),3_000_000);}
        for asset in assets {assert!(project.assets.contains(&asset));}
        project.validate().unwrap();
        let decoded=decode_manifest(&serde_json::to_vec(&project).unwrap(),"unused").unwrap();
        assert_eq!(decoded,project);
    }
}

#[test]
fn audio_past_video_end_and_after_video_keep_rate_offsets_and_fades() {
    let mut project=fixture();speed(&mut project,3000);
    let music=add(&mut project,"long-music",AssetKind::Audio,30_000_000,1_000_000,false);
    let later=add(&mut project,"later",AssetKind::Audio,6_000_000,5_000_000,false);
    let (track,index)=project.clip_position(&music).unwrap();
    project.tracks[track].clips[index].audio.fade_in_ticks=100_000;
    project.tracks[track].clips[index].audio.fade_out_ticks=200_000;
    let fast=project.clone();
    speed(&mut project,1000);
    assert_eq!(clip(&project,&music).timeline_start_ticks,3_000_000);
    assert_eq!(clip(&project,&music).duration_ticks,30_000_000);
    assert_eq!(clip(&project,&music).audio.fade_in_ticks,300_000);
    assert_eq!(clip(&project,&music).audio.fade_out_ticks,600_000);
    assert_eq!(clip(&project,&later).timeline_start_ticks,15_000_000);
    assert_eq!(clip(&project,&later).duration_ticks,6_000_000);
    speed(&mut project,3000);
    assert_eq!(clip(&project,&music),clip(&fast,&music));
    assert_eq!(clip(&project,&later),clip(&fast,&later));
    assert_eq!(project.duration_ticks,fast.duration_ticks);
}

#[test]
fn padded_manual_captions_and_element_animations_follow_the_same_clock() {
    let mut project=fixture();speed(&mut project,3000);
    let id=add(&mut project,"element",AssetKind::Image,3_000_000,1_000_000,true);
    let (track,index)=project.clip_position(&id).unwrap();
    project.tracks[track].clips[index].visual.animation_duration_ticks=100_000;
    project.tracks[track].clips[index].visual.entrance_animation=ElementAnimation::Fade;
    project.transcripts.push(TranscriptTrack {id:"captions".into(),language:"en".into(),source_track_id:None,
        segments:vec![TranscriptSegment {id:"manual".into(),start_ticks:1_000_000,end_ticks:2_000_000,linked_media:false,
            words:vec![TranscriptWord {id:"manual-word".into(),text:"manual".into(),start_ticks:1_200_000,end_ticks:1_800_000}]},
            TranscriptSegment {id:"words".into(),start_ticks:2_000_000,end_ticks:3_000_000,linked_media:true,
                words:vec![TranscriptWord {id:"word".into(),text:"hello".into(),start_ticks:2_000_000,end_ticks:3_000_000}]}]});
    speed(&mut project,1000);
    assert_eq!(clip(&project,&id).visual.animation_duration_ticks,300_000);
    assert_eq!(project.transcripts[0].segments[0].start_ticks,3_000_000);
    assert_eq!(project.transcripts[0].segments[0].end_ticks,6_000_000);
    assert_eq!(project.transcripts[0].segments[1].words[0].end_ticks,9_000_000);
    for kind in [TrackKind::Microphone,TrackKind::SystemAudio,TrackKind::Camera,TrackKind::Annotations] {
        let clip=&project.tracks.iter().find(|track|track.kind==kind).unwrap().clips[0];
        assert_eq!(clip.duration_ticks,12_000_000);assert_eq!(clip.source_duration_ticks(),12_000_000);
    }
}

#[test]
fn per_clip_speed_is_not_a_new_global_default_and_legacy_uniform_tracks_still_load() {
    let mut project=fixture();
    project.apply_edit(EditOperation::SetClipSpeed {clip_id:"clip-screen".into(),speed_milli:3000}).unwrap();
    let id=add(&mut project,"normal-audio",AssetKind::Audio,3_000_000,0,false);
    assert_eq!(clip(&project,&id).duration_ticks,3_000_000);
    // Whole-track reset is absolute even when the primary video already has a
    // matching per-clip override. Imported audio must still return to natural rate.
    let mut mixed=fixture();speed(&mut mixed,3000);
    let audio=add(&mut mixed,"mixed-audio",AssetKind::Audio,3_000_000,0,false);
    mixed.apply_edit(EditOperation::SetClipSpeed {clip_id:"clip-screen".into(),speed_milli:1000}).unwrap();
    assert!(!mixed.whole_track_speed_is_uniform(1000));
    speed(&mut mixed,1000);
    assert_eq!(clip(&mixed,&audio).duration_ticks,3_000_000);
    assert_eq!(clip(&mixed,&audio).source_duration_ticks(),3_000_000);
    assert!(mixed.whole_track_speed_is_uniform(1000));
    let mut legacy=serde_json::to_value(&project).unwrap();legacy.as_object_mut().unwrap().remove("timeline_speed_milli");
    let legacy=decode_manifest(&serde_json::to_vec(&legacy).unwrap(),"unused").unwrap();
    assert_eq!(legacy.whole_track_speed_milli(),3000);
    project.timeline_speed_milli=Some(0);assert!(project.validate().is_err());
}

#[test]
fn appended_footage_and_stills_use_the_global_speed_and_repeated_changes_do_not_compound() {
    let mut project=fixture();speed(&mut project,3000);
    for (id,kind) in [("footage",AssetKind::Video),("still",AssetKind::Image)] {
        project.assets.push(ProjectAsset {id:id.into(),kind,display_name:None,is_element:false,generated:false,
            relative_path:format!("{id}.{}",if kind==AssetKind::Video{"mp4"}else{"png"}),duration_ticks:6_000_000,waveform:None});
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:id.into()}).unwrap();
    }
    assert_eq!(project.tracks[0].clips.iter().map(|clip|clip.duration_ticks).collect::<Vec<_>>(),vec![4_000_000,2_000_000,2_000_000]);
    for rate in [1000,250,3000,500,1000] {speed(&mut project,rate);}
    assert_eq!(project.tracks[0].clips.iter().map(|clip|clip.duration_ticks).collect::<Vec<_>>(),vec![12_000_000,6_000_000,6_000_000]);
    assert_eq!(project.duration_ticks,24_000_000);
}

#[test]
fn caption_voice_created_at_three_times_speed_restores_natural_source_rate() {
    let mut project=fixture();speed(&mut project,3000);
    project.apply_edit(EditOperation::AddCaption {start_ticks:1_000_000,end_ticks:2_000_000,text:"Hello".into()}).unwrap();
    let transcript=project.transcripts[0].id.clone();
    assert_eq!(project.caption_voice_span_limit(&transcript,0).unwrap(),3_000_000);
    project.assets.push(ProjectAsset {id:"voice".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,
        relative_path:"voice.wav".into(),duration_ticks:3_000_000,waveform:None});
    project.install_caption_voice(&transcript,"caption-voice".into(),&["voice".into()]).unwrap();
    assert_eq!(clip(&project,"clip-voice").duration_ticks,1_000_000);
    assert_eq!(clip(&project,"clip-voice").source_duration_ticks(),3_000_000);
    speed(&mut project,1000);
    assert_eq!(clip(&project,"clip-voice").duration_ticks,3_000_000);
    assert_eq!(clip(&project,"clip-voice").source_duration_ticks(),3_000_000);
    assert_eq!(project.transcripts[0].segments[0].start_ticks,3_000_000);
}

#[test]
fn transitions_and_source_zoom_corrections_survive_audio_added_at_maximum_speed() {
    let mut project=fixture();
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:6_000_000}).unwrap();
    project.apply_edit(EditOperation::SetTransitions {scope:TransitionEditScope::AllCuts {track_id:"track-screen".into()},
        transition:Some(ClipTransition {kind:TransitionKind::Fade,duration_ticks:500_000,inserted:true,speed_base_duration_ticks:None})}).unwrap();
    project.apply_edit(EditOperation::SetZoomOverride {zoom:ZoomOverride {id:"zoom".into(),start_ticks:1_000_000,end_ticks:2_000_000,
        enter_ticks:100_000,exit_ticks:100_000,scale_milli:1500,focus_x:5000,focus_y:5000}}).unwrap();
    let zooms=project.zoom_overrides.clone();
    speed(&mut project,3000);
    let audio=add(&mut project,"music",AssetKind::Audio,30_000_000,0,false);
    assert_eq!(clip(&project,&audio).duration_ticks,10_000_000);
    speed(&mut project,1000);
    assert!(clip(&project,&audio).duration_ticks.abs_diff(30_000_000)<=10);
    assert_eq!(project.zoom_overrides,zooms,"Source-time zoom corrections must never be retimed twice");
    assert_eq!(project.tracks[0].clips[0].transition_out.unwrap().duration_ticks,500_000);
    assert_eq!(project.tracks[0].clips[0].source_duration_ticks(),6_000_000);
}

fn created_project_with_video() -> ProjectManifest {
    let mut project=ProjectManifest::blank("created");
    project.assets.push(ProjectAsset {id:"v".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,
        relative_path:"v.mp4".into(),duration_ticks:6_000_000,waveform:None});
    project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"v".into()}).unwrap();
    project
}

#[test]
fn created_project_video_track_speed_changes_and_restores() {
    let mut project=created_project_with_video();
    for rate in [2000,500,3000,1000] {
        speed(&mut project,rate);
        project.validate().unwrap();
        assert_eq!(project.tracks[0].clips[0].duration_ticks,6_000_000*1000/u64::from(rate));
        assert!(project.whole_track_speed_is_uniform(rate));
    }
}

#[test]
fn created_project_with_many_kinds_of_content_changes_speed_for_every_track() {
    let mut project=ProjectManifest::blank("created");
    for (id,kind) in [("v1",AssetKind::Video),("v2",AssetKind::Video),("img",AssetKind::Image)] {
        project.assets.push(ProjectAsset {id:id.into(),kind,display_name:Some(id.into()),is_element:false,generated:false,
            relative_path:format!("{id}.bin"),duration_ticks:6_000_000,waveform:None});
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:id.into()}).unwrap();
    }
    project.apply_edit(EditOperation::SetTransitions {scope:TransitionEditScope::AllCuts {track_id:"track-screen".into()},
        transition:Some(ClipTransition {kind:TransitionKind::Fade,duration_ticks:500_000,inserted:true,speed_base_duration_ticks:None})}).unwrap();
    let audio=add(&mut project,"music",AssetKind::Audio,9_000_000,1_000_000,false);
    let overlay=add(&mut project,"overlay",AssetKind::Video,3_000_000,2_000_000,false);
    let element=add(&mut project,"el",AssetKind::Image,3_000_000,2_000_000,true);
    for rate in [2000,250,3000,500,1000] {
        speed(&mut project,rate);
        project.validate().unwrap();
        for id in ["clip-v1-1","clip-v2-1","clip-img-1"] {
            assert_eq!(clip(&project,id).speed_milli,rate,"{id} at {rate}");
            assert_eq!(clip(&project,id).duration_ticks,6_000_000*1000/u64::from(rate),"{id} at {rate}");
        }
        for id in [&audio,&overlay,&element] {
            assert_eq!(clip(&project,id).source_duration_ticks()*1000/u64::from(rate),clip(&project,id).duration_ticks,"{id} at {rate}");
        }
    }
}
