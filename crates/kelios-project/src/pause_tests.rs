use super::*;
fn fixture()->ProjectManifest {
    let mut project=ProjectManifest::new("pauses",4.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");project
}
fn add(project:&mut ProjectManifest,id:&str,at:u64,duration:u64) {
    project.apply_edit(EditOperation::SetTimelinePause {pause:TimelinePause{id:id.into(),at_ticks:at,duration_ticks:duration}}).unwrap();
}
#[test]
fn holds_preserve_clips_and_map_both_sides_without_drift() {
    let mut project=fixture();let tracks=project.tracks.clone();
    add(&mut project,"first",1_000_000,2_000_000);add(&mut project,"second",3_000_000,1_000_000);
    assert_eq!(project.tracks,tracks);assert_eq!(project.duration_ticks,4_000_000);
    let map=project.pause_map();assert_eq!(map.output_duration_ticks,7_000_000);
    for (output,project_ticks,holding) in [(999_999,999_999,false),(1_000_000,1_000_000,true),(2_999_999,1_000_000,true),
        (3_000_000,1_000_000,false),(5_000_000,3_000_000,true),(6_000_000,3_000_000,false),(7_000_000,4_000_000,false)] {
        let sample=map.sample(output);assert_eq!(sample.project_ticks,project_ticks);assert_eq!(sample.hold_index.is_some(),holding);
    }
    assert_eq!(map.output_at(1_000_000),1_000_000);assert_eq!(map.output_at(3_000_000),5_000_000);
    for time in (0..4_000_000).step_by(77_777) {assert_eq!(map.sample(map.output_at(time)).project_ticks,time);}
}
#[test]
fn cut_holds_keep_outgoing_frame_and_start_and_end_are_supported() {
    let mut project=fixture();project.apply_edit(EditOperation::Split{clip_id:"clip-screen".into(),timeline_ticks:2_000_000}).unwrap();
    add(&mut project,"start",0,1_000_000);add(&mut project,"cut",2_000_000,1_000_000);add(&mut project,"end",4_000_000,1_000_000);
    let map=project.pause_map();assert_eq!(map.spans[0].freeze_ticks,0);
    assert_eq!(map.spans[1].freeze_ticks,1_966_667);assert_eq!(map.spans[2].freeze_ticks,3_966_667);
    assert_eq!(map.sample(6_999_999).hold_index,Some(2));assert_eq!(map.sample(7_000_000).project_ticks,4_000_000);
}
#[test]
fn pause_edits_are_transactional_and_round_trip_without_touching_media() {
    let mut project=fixture();add(&mut project,"one",1_000_000,500_000);
    let saved=project.clone();
    assert!(project.apply_edit(EditOperation::SetTimelinePause {pause:TimelinePause{id:"two".into(),at_ticks:1_000_000,duration_ticks:1_000_000}}).is_err());
    assert_eq!(project,saved);
    let text=serde_json::to_vec(&project).unwrap();assert_eq!(decode_manifest(&text,"pauses").unwrap(),project);
    project.apply_edit(EditOperation::RemoveTimelinePause{id:"one".into()}).unwrap();assert!(project.timeline_pauses.is_empty());
    assert_eq!(project.tracks,saved.tracks);
}
#[test]
fn old_projects_default_to_no_pauses_and_timeline_edits_keep_markers_anchored() {
    let mut project=fixture();let mut json=serde_json::to_value(&project).unwrap();json["schema_version"]=32.into();
    let loaded=decode_manifest(&serde_json::to_vec(&json).unwrap(),"pauses").unwrap();assert!(loaded.timeline_pauses.is_empty());
    add(&mut project,"anchor",3_000_000,1_000_000);
    project.apply_edit(EditOperation::TrimEnd{clip_id:"clip-screen".into(),delta_ticks:2_000_000}).unwrap();
    assert_eq!(project.timeline_pauses[0].at_ticks,3_000_000);assert_eq!(project.duration_ticks,3_000_000);
    project.apply_edit(EditOperation::RemoveTimelinePause{id:"anchor".into()}).unwrap();assert_eq!(project.duration_ticks,2_000_000);
}
#[test]
fn an_end_hold_retains_the_last_partial_frame() {
    let mut project=fixture();project.duration_ticks=4_000_001;
    add(&mut project,"end",4_000_001,1_000_000);
    assert_eq!(project.pause_map().spans[0].freeze_ticks,4_000_000);
}
#[test]
fn fractional_frame_rates_quantize_pauses_consistently() {
    let mut project=fixture();project.frame_rate=FrameRate{numerator:30_000,denominator:1001};
    add(&mut project,"fractional",1_000_000,1_000_000);
    assert_eq!(project.timeline_pauses[0].at_ticks,1_001_000);assert_eq!(project.timeline_pauses[0].duration_ticks,1_001_000);
    assert_eq!(project.pause_map().sample(2_002_000).project_ticks,1_001_000);
    project.timeline_pauses.clear();
    for frame in 0..100 {let at=project.timeline_frame_ticks(frame);add(&mut project,&format!("hold-{frame}"),at,33_367);}
    assert_eq!(project.pause_map().output_duration_ticks,project.duration_ticks+project.timeline_frame_ticks(100),"Round cumulative hold frames once, rather than accumulating microsecond rounding");
}
