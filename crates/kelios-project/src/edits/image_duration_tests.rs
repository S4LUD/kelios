use super::*;

fn project()->(ProjectManifest,String) {
    let mut project=ProjectManifest::new("image-duration",4.0,30);
    for kind in [TrackKind::Screen,TrackKind::Microphone,TrackKind::Camera] {
        project.add_recording_track(kind,format!("{}.mp4",kind.stable_name()));
    }
    project.assets.push(ProjectAsset{id:"photo".into(),kind:AssetKind::Image,display_name:None,is_element:false,generated:false,
        relative_path:"photo.png".into(),duration_ticks:1_000_000,waveform:None});
    project.apply_edit(EditOperation::AppendAssetToVideoTrack{asset_id:"photo".into()}).unwrap();
    let id=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id=="photo").unwrap().id.clone();
    (project,id)
}
#[test]
fn still_images_extend_beyond_asset_and_project_duration_transactionally() {
    let (mut project,id)=project();let original=project.clone();
    project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:-9_000_000}).unwrap();
    assert_eq!(project.duration_ticks,14_000_000);
    let image=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap();
    assert_eq!(image.duration_ticks,10_000_000);assert_eq!(image.source_start_ticks,0);
    assert_eq!(project.assets,original.assets);assert!(project.validate().is_ok());
    let extended=project.clone();
    assert!(project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:10_000_000}).is_err());assert_eq!(project,extended);
    project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:9_000_000}).unwrap();
    assert_eq!(project.duration_ticks,original.duration_ticks);assert_eq!(project.assets,original.assets);
    let image=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap();
    assert_eq!(image.duration_ticks,1_000_000);assert_eq!(image.timeline_start_ticks,4_000_000);assert!(project.validate().is_ok());
}
#[test]
fn resizing_image_ripples_later_recording_and_keeps_sidecars_aligned() {
    let (mut project,id)=project();
    project.apply_edit(EditOperation::Move{clip_id:id.clone(),delta_ticks:-4_000_000}).unwrap();
    project.apply_edit(EditOperation::TrimEnd{clip_id:id,delta_ticks:-2_000_000}).unwrap();
    let screen=project.tracks.iter().find(|track|track.kind==TrackKind::Screen).unwrap();
    assert_eq!(screen.clips[0].duration_ticks,3_000_000);assert_eq!(screen.clips[1].timeline_start_ticks,3_000_000);
    for track in project.tracks.iter().filter(|track|matches!(track.kind,TrackKind::Microphone|TrackKind::Camera)) {
        assert_eq!(track.clips[0].timeline_start_ticks,3_000_000);assert_eq!(track.clips[0].source_start_ticks,0);assert_eq!(track.clips[0].duration_ticks,4_000_000);
    }
    assert_eq!(project.duration_ticks,7_000_000);assert!(project.validate().is_ok());
}
#[test]
fn still_extension_keeps_retimed_source_ratio() {
    let (mut project,id)=project();
    project.apply_edit(EditOperation::SetTrackSpeed{track_id:"track-screen".into(),speed_milli:2000}).unwrap();
    project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:-1_000_000}).unwrap();
    let image=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap();
    assert_eq!(image.duration_ticks,1_500_000);assert_eq!(image.source_duration_ticks(),3_000_000);assert!(project.validate().is_ok());
}
