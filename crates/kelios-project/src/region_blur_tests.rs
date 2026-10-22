use super::*;

fn fixture()->(ProjectManifest,String) {
    let mut project=ProjectManifest::new("region-blur",5.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.assets.push(ProjectAsset{id:"blur".into(),kind:AssetKind::Image,display_name:Some("Blur region".into()),is_element:true,generated:true,relative_path:"blur.svg".into(),duration_ticks:5_000_000,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"blur".into(),timeline_start_ticks:1_000_000,as_element:true}).unwrap();
    let clip=project.tracks.iter_mut().find(|t|t.kind==TrackKind::Stickers).unwrap().clips.first_mut().unwrap();
    clip.visual.scale_milli=300;
    clip.visual.region_blur=Some(RegionBlur{height_milli:200,strength_percent:60});
    let id=clip.id.clone();
    (project,id)
}

#[test]
fn region_geometry_and_json_roundtrip_are_stable() {
    let (project,id)=fixture();project.validate().unwrap();
    let visual=project.tracks.iter().flat_map(|t|&t.clips).find(|c|c.id==id).unwrap().visual;
    assert_eq!(visual.blur_rect_milli(),Some([350,400,300,200]));
    for (x,y,expected) in [(-1000,-1000,[0,0,300,200]),(1000,1000,[700,800,300,200])] {
        assert_eq!(VisualAdjustment{position_x_milli:x,position_y_milli:y,..visual}.blur_rect_milli(),Some(expected));
    }
    let json=serde_json::to_vec(&project).unwrap();
    assert_eq!(decode_manifest(&json,"roundtrip").unwrap(),project);
    let mut old=serde_json::to_value(ProjectManifest::new("old",1.0,30)).unwrap();
    old["schema_version"]=28.into();
    let loaded=decode_manifest(&serde_json::to_vec(&old).unwrap(),"old").unwrap();
    assert_eq!(loaded.schema_version,CURRENT_SCHEMA_VERSION);
}

#[test]
fn blur_edits_are_validated_atomic_and_follow_normal_timeline_operations() {
    let (mut project,id)=fixture();
    let original=project.clone();
    for invalid in [RegionBlur{height_milli:0,strength_percent:60},RegionBlur{height_milli:1001,strength_percent:60},RegionBlur{height_milli:200,strength_percent:0},RegionBlur{height_milli:200,strength_percent:101}] {
        assert!(project.apply_edit(EditOperation::PatchElementVisual{clip_id:id.clone(),patch:ElementVisualPatch{region_blur:Some(invalid),..Default::default()}}).is_err());
        assert_eq!(project,original);
    }
    assert!(project.apply_edit(EditOperation::PatchElementVisual{clip_id:id.clone(),patch:ElementVisualPatch{opacity_milli:Some(500),..Default::default()}}).is_err());
    assert_eq!(project,original);
    project.apply_edit(EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:-1_000_000}).unwrap();
    project.apply_edit(EditOperation::Move{clip_id:id.clone(),delta_ticks:500_000}).unwrap();
    project.apply_edit(EditOperation::DuplicateElement{clip_id:id.clone()}).unwrap();
    assert_eq!(project.tracks.iter().flat_map(|t|&t.clips).filter(|c|c.visual.region_blur.is_some()).count(),2);
    project.apply_edit(EditOperation::DeleteClip{clip_id:id}).unwrap();
    assert_eq!(project.tracks.iter().flat_map(|t|&t.clips).filter(|c|c.visual.region_blur.is_some()).count(),1);
}
