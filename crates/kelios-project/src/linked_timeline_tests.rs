use super::*;
const S:u64=1_000_000;
fn fixture()->ProjectManifest {
    let mut project=ProjectManifest::blank("linked sections");
    for id in ["a","b","c"] {
        project.assets.push(ProjectAsset {id:id.into(),kind:AssetKind::Image,display_name:None,
            relative_path:format!("{id}.png"),duration_ticks:2*S,is_element:false,generated:false,waveform:None});
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:id.into()}).unwrap();
    }
    project.assets.push(ProjectAsset {id:"voice".into(),kind:AssetKind::Audio,display_name:None,
        relative_path:"voice.wav".into(),duration_ticks:12*S,is_element:false,generated:false,waveform:None});
    let clips=(0..3).map(|index| {let mut clip=project.tracks[0].clips[index].clone();
        clip.id=format!("voice-{index}");clip.asset_id="voice".into();clip.source_start_ticks=index as u64*2*S;clip
    }).collect();
    project.tracks.push(ProjectTrack {id:"voice-track".into(),kind:TrackKind::Audio,name:"Voice".into(),muted:false,clips});
    for index in 0..3 {project.apply_edit(EditOperation::AddCaption {start_ticks:index*2*S,end_ticks:(index+1)*2*S,text:format!("Section {index}")}).unwrap();}
    project
}
fn section(project:&ProjectManifest,index:usize)->Vec<String> {
    vec![project.tracks[0].clips[index].id.clone(),format!("voice-{index}"),format!("caption-segment:{}",project.transcripts[0].segments[index].id)]
}
fn start(project:&ProjectManifest,id:&str)->u64 {project.selection_timing_preview(&[id.into()],SelectionTransform::Move,0)[0].1}
fn link(project:&mut ProjectManifest,index:usize)->Vec<String> {let ids=section(project,index);project.apply_edit(EditOperation::LinkClips {ids:ids.clone()}).unwrap();ids}

#[test]
fn linking_survives_save_reopen_and_unlinking_any_member_dissolves_the_group() {
    let mut project=fixture();let ids=link(&mut project,1);
    let saved=encode_manifest(&project).unwrap();let mut loaded=decode_manifest(&saved,"legacy").unwrap();
    assert_eq!(loaded,project);assert_eq!(loaded.expand_linked_ids(&[ids[0].clone()]).len(),3);
    loaded.apply_edit(EditOperation::UnlinkClips {ids:vec![ids[1].clone()]}).unwrap();
    assert!(loaded.linked_clips.is_empty());assert_eq!(loaded.tracks,project.tracks);
    let mut old:serde_json::Value=serde_json::from_slice(&saved).unwrap();old["schema_version"]=30.into();old.as_object_mut().unwrap().remove("linked_clips");
    assert!(decode_manifest(&serde_json::to_vec(&old).unwrap(),"legacy").unwrap().linked_clips.is_empty());
}
#[test]
fn moving_one_member_moves_the_whole_section_and_words_without_changing_source_assets() {
    let mut project=fixture();let ids=link(&mut project,2);let original=project.clone();
    project.apply_edit(EditOperation::Move {clip_id:ids[1].clone(),delta_ticks:S as i64}).unwrap();
    for id in &ids {assert_eq!(start(&project,id),start(&original,id)+S);}
    assert_eq!(project.transcripts[0].segments[2].words[0].start_ticks,5*S);
    assert_eq!(project.duration_ticks,7*S);assert_eq!(project.assets,original.assets);
    assert_eq!(project.tracks[0].clips[0],original.tracks[0].clips[0]);
    assert_eq!(project.tracks[1].clips[2].source_start_ticks,4*S);
}
#[test]
fn extending_an_earlier_image_shifts_multiple_linked_sections_atomically() {
    let mut project=fixture();let second=link(&mut project,1);let third=link(&mut project,2);let original=project.clone();
    project.apply_edit(EditOperation::TrimEnd {clip_id:project.tracks[0].clips[0].id.clone(),delta_ticks:-(S as i64)}).unwrap();
    for id in second.iter().chain(&third) {assert_eq!(start(&project,id),start(&original,id)+S);}
    assert_eq!(project.duration_ticks,7*S);assert_eq!(project.assets,original.assets);project.validate().unwrap();
}
#[test]
fn extending_a_linked_section_resizes_its_members_and_shifts_later_linked_sections() {
    let mut project=fixture();let first=link(&mut project,0);let second=link(&mut project,1);let third=link(&mut project,2);let original=project.clone();
    project.apply_edit(EditOperation::TrimEnd {clip_id:first[0].clone(),delta_ticks:-(S as i64)/2}).unwrap();
    for (_,_,duration) in project.selection_timing_preview(&first,SelectionTransform::Move,0) {assert_eq!(duration,5*S/2);}
    for id in second.iter().chain(&third) {assert_eq!(start(&project,id),start(&original,id)+S/2);}
    assert_eq!(project.duration_ticks,13*S/2);project.validate().unwrap();
}
#[test]
fn illegal_linked_resize_or_collision_rolls_back_every_lane_and_caption_word() {
    let mut project=fixture();let ids=link(&mut project,2);let original=project.clone();
    assert!(project.apply_edit(EditOperation::TrimEnd {clip_id:ids[0].clone(),delta_ticks:-20_000_000}).is_err());assert_eq!(project,original);
    assert!(project.apply_edit(EditOperation::Move {clip_id:ids[0].clone(),delta_ticks:-1_000_000}).is_err());assert_eq!(project,original);
}
#[test]
fn caption_inspector_timing_changes_follow_the_saved_links() {
    let mut project=fixture();let ids=link(&mut project,2);let original=project.clone();
    let segment_id=project.transcripts[0].segments[2].id.clone();
    project.apply_edit(EditOperation::SetCaptionTiming {segment_id,start_ticks:5*S,end_ticks:7*S}).unwrap();
    for id in ids {assert_eq!(start(&project,&id),start(&original,&id)+S);}
    project.validate().unwrap();
}

#[test]
fn deleting_a_linked_member_removes_the_section_atomically_and_preserves_other_gaps() {
    let mut project=fixture();let ids=link(&mut project,1);let original=project.clone();
    project.apply_edit(EditOperation::DeleteSelection {ids:vec![ids[1].clone()]}).unwrap();
    let remaining=project.selectable_timeline_ids();
    assert!(ids.iter().all(|id|!remaining.contains(id)));
    assert_eq!(project.tracks[0].clips[0],original.tracks[0].clips[0]);
    assert_eq!(project.tracks[0].clips[1],original.tracks[0].clips[2]);
    assert_eq!(project.tracks[1].clips[1],original.tracks[1].clips[2]);
    assert_eq!(project.transcripts[0].segments[1],original.transcripts[0].segments[2]);
    assert_eq!(project.assets,original.assets);assert!(project.linked_clips.is_empty());
    assert_eq!(project.duration_ticks,6*S);project.validate().unwrap();
}

#[test]
fn deleting_a_mixed_unlinked_selection_removes_only_the_requested_clips_and_caption() {
    let mut project=fixture();let original=project.clone();
    let ids=vec![section(&project,1)[0].clone(),section(&project,0)[1].clone(),section(&project,2)[2].clone()];
    project.apply_edit(EditOperation::DeleteSelection {ids:ids.clone()}).unwrap();
    let remaining=project.selectable_timeline_ids();assert!(ids.iter().all(|id|!remaining.contains(id)));
    assert_eq!(project.tracks[0].clips[0],original.tracks[0].clips[0]);
    assert_eq!(project.tracks[0].clips[1],original.tracks[0].clips[2]);
    assert_eq!(project.tracks[1].clips,original.tracks[1].clips[1..]);
    assert_eq!(project.transcripts[0].segments,original.transcripts[0].segments[..2]);
    assert_eq!(project.assets,original.assets);project.validate().unwrap();
}

#[test]
fn invalid_bulk_delete_never_leaves_a_partially_deleted_selection() {
    let mut project=fixture();let ids=link(&mut project,1);let original=project.clone();
    for ids in [vec![],vec![ids[0].clone(),"missing".into()],vec![ids[0].clone(),ids[0].clone()],vec![ids[0].clone();513]] {
        assert!(project.apply_edit(EditOperation::DeleteSelection {ids}).is_err());assert_eq!(project,original);
    }
    project.apply_edit(EditOperation::DeleteSelection {ids:project.selectable_timeline_ids()}).unwrap();
    assert_eq!(project.duration_ticks,0);assert!(!project.has_timeline_content());assert!(!project.captions_enabled);
    assert!(project.linked_clips.is_empty());assert_eq!(project.assets,original.assets);project.validate().unwrap();
}

#[test]
fn bulk_deleting_linked_capture_footage_keeps_recording_audio_in_sync() {
    let mut project=ProjectManifest::new("recorded section",6.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::Microphone,"microphone.wav");
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:3*S}).unwrap();
    project.apply_edit(EditOperation::AddCaption {start_ticks:3*S,end_ticks:4*S,text:"Remove this section".into()}).unwrap();
    let ids=vec![project.tracks[0].clips[1].id.clone(),format!("caption-segment:{}",project.transcripts[0].segments[0].id)];
    project.apply_edit(EditOperation::LinkClips {ids:ids.clone()}).unwrap();
    project.apply_edit(EditOperation::DeleteSelection {ids:vec![ids[1].clone()]}).unwrap();
    assert_eq!(project.tracks[0].clips.len(),1);assert_eq!(project.tracks[1].clips.len(),1);
    assert_eq!(project.tracks[1].clips[0].duration_ticks,3*S);assert_eq!(project.duration_ticks,3*S);
    assert!(project.transcripts.is_empty());project.validate().unwrap();
}
#[test]
fn links_merge_and_deleted_members_are_pruned_without_dangling_references() {
    let mut project=fixture();let ids=link(&mut project,2);
    project.apply_edit(EditOperation::LinkClips {ids:vec![ids[0].clone(),project.tracks[0].clips[1].id.clone()]}).unwrap();
    assert_eq!(project.linked_clips.len(),1);assert_eq!(project.linked_clips[0].len(),4);
    project.apply_edit(EditOperation::DeleteClip {clip_id:ids[1].clone()}).unwrap();
    assert!(!project.linked_clips[0].contains(&ids[1]));project.validate().unwrap();
    let original=project.clone();
    assert!(project.apply_edit(EditOperation::LinkClips {ids:vec!["missing".into(),ids[0].clone()]}).is_err());assert_eq!(project,original);
}
#[test]
fn moving_to_free_space_preserves_leading_and_internal_gaps_and_other_clips() {
    let mut project=fixture();let original=project.clone();let id=project.tracks[0].clips[0].id.clone();
    project.apply_edit(EditOperation::Move {clip_id:id.clone(),delta_ticks:8_000_000}).unwrap();
    assert_eq!(start(&project,&id),8*S);assert_eq!(project.tracks[0].clips[0],original.tracks[0].clips[1]);
    assert_eq!(project.tracks[0].clips[1],original.tracks[0].clips[2]);
    assert_eq!(project.duration_ticks,10*S);assert_eq!(project.assets,original.assets);
    for time in [S,7*S] {assert!(!project.tracks[0].clips.iter().any(|clip|time>=clip.timeline_start_ticks && time<clip.timeline_start_ticks+clip.duration_ticks));}
}
#[test]
fn adjacent_imported_images_and_videos_support_transitions_but_gaps_do_not() {
    let mut project=fixture();project.assets[1].kind=AssetKind::Video;
    let cuts=project.video_transition_cuts("track-screen").unwrap();assert_eq!(cuts.len(),2);
    project.apply_edit(EditOperation::SetTransitions {scope:TransitionEditScope::AllCuts {track_id:"track-screen".into()},
        transition:Some(ClipTransition {kind:TransitionKind::Fade,duration_ticks:S/2,inserted:false,speed_base_duration_ticks:None})}).unwrap();
    assert!(project.tracks[0].clips[..2].iter().all(|clip|clip.transition_out.is_some()));
    let id=project.tracks[0].clips[2].id.clone();project.apply_edit(EditOperation::Move {clip_id:id,delta_ticks:S as i64}).unwrap();
    assert_eq!(project.video_transition_cuts("track-screen").unwrap().len(),1);assert!(project.tracks[0].clips[1].transition_out.is_none());
}
