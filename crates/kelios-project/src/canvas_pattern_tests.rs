use super::*;

fn fixture() -> ProjectManifest {
    let mut project=ProjectManifest::new("pattern",4.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::SystemAudio,"audio.wav");
    project.assets.push(ProjectAsset {id:"logo".into(),kind:AssetKind::Image,display_name:Some("Brand.png".into()),
        is_element:true,generated:false,relative_path:"assets/imports/logo.png".into(),duration_ticks:5_000_000,waveform:None});
    project
}

#[test]
fn pattern_roundtrips_without_modifying_timeline_and_starts_black() {
    let mut project=fixture();let before=project.clone();
    let operation=EditOperation::SetCanvasPattern {settings:Some(CanvasPattern::new("logo".into()))};
    let operation=serde_json::from_value(serde_json::to_value(operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.output_canvas.ambient.mode,CanvasBackgroundMode::ImagePattern);
    assert_eq!(project.output_canvas.background_rgb,0);
    assert!(project.asset_is_in_use("logo"));
    assert_eq!(project.tracks,before.tracks);assert_eq!(project.assets,before.assets);
    assert_eq!(project.duration_ticks,before.duration_ticks);
    let decoded=decode_manifest(&encode_manifest(&project).unwrap(),"reopen").unwrap();
    assert_eq!(decoded,project);
}

#[test]
fn sizing_switching_and_removal_preserve_color_and_assets_for_undo() {
    let mut project=fixture();
    project.apply_edit(EditOperation::SetCanvasPattern {settings:Some(CanvasPattern::new("logo".into()))}).unwrap();
    project.apply_edit(EditOperation::PatchOutputCanvas {aspect:None,background_rgb:Some(0x123456),padding_percent:None}).unwrap();
    let mut settings=project.canvas_pattern.clone().unwrap();settings.size_percent=20;settings.spacing_percent=75;
    project.apply_edit(EditOperation::SetCanvasPattern {settings:Some(settings.clone())}).unwrap();
    assert_eq!(project.output_canvas.background_rgb,0x123456);
    let mut ambient=project.output_canvas.ambient;ambient.mode=CanvasBackgroundMode::Color;
    project.apply_edit(EditOperation::SetCanvasAmbient {settings:ambient}).unwrap();
    assert_eq!(project.canvas_pattern,Some(settings));
    project.apply_edit(EditOperation::SetCanvasPattern {settings:None}).unwrap();
    assert_eq!(project.output_canvas.ambient.mode,CanvasBackgroundMode::Color);
    assert_eq!(project.output_canvas.background_rgb,0x123456);
    assert!(project.assets.iter().any(|asset|asset.id=="logo"));
}

#[test]
fn invalid_patterns_fail_transactionally() {
    let before=fixture();
    for (id,size,spacing) in [("missing",12,50),("asset-screen",12,50),("logo",0,50),("logo",31,50),("logo",12,101)] {
        let mut project=before.clone();
        assert!(project.apply_edit(EditOperation::SetCanvasPattern {settings:Some(CanvasPattern {asset_id:id.into(),size_percent:size,spacing_percent:spacing})}).is_err());
        assert_eq!(project,before);
    }
    let mut project=before.clone();let mut ambient=project.output_canvas.ambient;ambient.mode=CanvasBackgroundMode::ImagePattern;
    assert!(project.apply_edit(EditOperation::SetCanvasAmbient {settings:ambient}).is_err());
    assert_eq!(project,before);
}

#[test]
fn existing_schema_23_projects_gain_no_pattern_or_color_changes() {
    let project=fixture();let mut value=serde_json::to_value(&project).unwrap();
    value["schema_version"]=23.into();value.as_object_mut().unwrap().remove("canvas_pattern");
    assert_eq!(decode_manifest(&serde_json::to_vec(&value).unwrap(),"old").unwrap(),project);
}

#[test]
fn tile_geometry_is_relative_to_short_side_and_uses_integer_spacing() {
    let settings=CanvasPattern::new("logo".into());
    assert_eq!(settings.tile_geometry(1000,1800),(120,180));
    assert_eq!(settings.tile_geometry(1800,1000),(120,180));
    assert_eq!(CanvasPattern {spacing_percent:0,..settings.clone()}.tile_geometry(1000,1800),(120,120));
    assert_eq!(CanvasPattern {size_percent:5,spacing_percent:100,..settings}.tile_geometry(160,286),(8,16));
}
