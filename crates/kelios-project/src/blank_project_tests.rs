use super::*;

fn asset(id:&str,kind:AssetKind,element:bool)->ProjectAsset {
    ProjectAsset {id:id.into(),kind,display_name:Some(id.into()),is_element:element,
        generated:false,relative_path:format!("{id}.bin"),duration_ticks:2_000_000,waveform:None}
}

#[test]
fn blank_project_round_trips_with_no_recording_or_media() {
    let project=ProjectManifest::blank("Untitled project");
    project.validate().unwrap();
    assert_eq!(project.duration_ticks,0);
    assert!(project.assets.is_empty());
    assert!(project.recording_source_asset_id.is_none());
    assert!(!project.has_timeline_content());
    assert_eq!(project.tracks.len(),1);
    assert_eq!(project.tracks[0].kind,TrackKind::Screen);
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"legacy").unwrap(),project);
}

#[test]
fn imported_main_video_or_image_establishes_a_real_timeline() {
    for kind in [AssetKind::Video,AssetKind::Image] {
        let mut project=ProjectManifest::blank("From imported media");
        project.assets.push(asset("first",kind,false));
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"first".into()}).unwrap();
        assert_eq!(project.duration_ticks,2_000_000);
        assert!(project.has_timeline_content());
        assert_eq!(project.tracks[0].clips.len(),1);
        assert_eq!(project.canvas_reference_asset().unwrap().id,"first");
        assert!(project.recording_source_asset_id.is_none());
        project.validate().unwrap();
    }
}

#[test]
fn audio_or_an_element_can_start_a_blank_project_without_a_hidden_video() {
    for (kind,element) in [(AssetKind::Audio,false),(AssetKind::Image,true)] {
        let mut project=ProjectManifest::blank("From audio or text");
        project.assets.push(asset("first",kind,element));
        project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"first".into(),timeline_start_ticks:0,as_element:element}).unwrap();
        assert_eq!(project.duration_ticks,2_000_000);
        assert!(project.has_timeline_content());
        assert!(project.tracks[0].clips.is_empty());
        assert!(project.canvas_reference_asset().is_none());
        project.validate().unwrap();
    }
}

#[test]
fn empty_projects_still_reject_out_of_bounds_placements() {
    let mut project=ProjectManifest::blank("Empty");
    project.assets.push(asset("first",AssetKind::Image,true));
    let original=project.clone();
    assert!(project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"first".into(),timeline_start_ticks:1,as_element:true}).is_err());
    assert_eq!(project,original);
}
