use super::*;

fn fill(x:u8,y:u8)->OutputCanvas {
    OutputCanvas {framing:CanvasFraming {fit:CanvasFit::Fill,x_percent:x,y_percent:y},..Default::default()}
}

#[test]
fn landscape_video_fills_portrait_without_stretching_and_centers_by_default() {
    let source=(160.0,90.0);let target=(90.0,160.0);
    let fitted=OutputCanvas::default().placement(source,target);
    assert_eq!((fitted.width,fitted.height),(90.0,50.625));
    assert_eq!(fitted.left,0.0);assert_eq!(fitted.top,54.6875);
    let filled=fill(50,50).placement(source,target);
    assert!((filled.height-160.0).abs()<0.000_001);
    assert!((filled.width/filled.height-160.0/90.0).abs()<0.000_001);
    assert!((filled.left+(filled.width-90.0)/2.0).abs()<0.000_001);
    assert!(filled.left<0.0);assert_eq!(filled.top,0.0);
    assert_eq!(fill(0,50).placement(source,target).left,0.0);
    assert!((fill(100,50).placement(source,target).left-(90.0-filled.width)).abs()<0.000_001);
}

#[test]
fn normalized_portrait_sources_keep_their_aspect_and_vertical_position() {
    let source=(9.0/16.0,1.0);let target=(100.0,100.0);
    let fitted=OutputCanvas::default().placement(source,target);
    assert_eq!(fitted.width,56.25);assert_eq!(fitted.height,100.0);
    let centered=fill(50,50).placement(source,target);
    assert_eq!(centered.width,100.0);assert!(centered.height>100.0);
    assert_eq!(fill(50,0).placement(source,target).top,0.0);
    assert!((fill(50,100).placement(source,target).top-(100.0-centered.height)).abs()<0.000_001);
}

#[test]
fn padding_is_a_separate_inner_viewport_for_fit_and_fill() {
    let mut canvas=fill(50,50);canvas.padding_percent=10;
    let placed=canvas.placement((160.0,90.0),(90.0,160.0));
    assert!((placed.height-142.0).abs()<0.000_001);
    assert_eq!(placed.top,9.0);
    canvas.framing.fit=CanvasFit::Fit;
    let fitted=canvas.placement((160.0,90.0),(90.0,160.0));
    assert_eq!(fitted.width,72.0);assert_eq!(fitted.left,9.0);
}

#[test]
fn framing_edits_roundtrip_without_changing_timing_sources_or_background() {
    let mut project=ProjectManifest::new("framing",4.0,30);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.add_recording_track(TrackKind::Audio,"music.wav");
    let before=project.clone();
    let operation=EditOperation::SetCanvasFraming {settings:fill(20,80).framing};
    assert!(!operation.changes_timeline_extent());
    let operation=serde_json::from_value(serde_json::to_value(operation).unwrap()).unwrap();
    project.apply_edit(operation).unwrap();
    assert_eq!(project.tracks,before.tracks);assert_eq!(project.assets,before.assets);
    assert_eq!(project.duration_ticks,before.duration_ticks);
    assert_eq!(project.output_canvas.background_rgb,before.output_canvas.background_rgb);
    assert_eq!(project.output_canvas.dimensions(160,90),before.output_canvas.dimensions(160,90),"Framing does not change output resolution");
    assert_eq!(decode_manifest(&encode_manifest(&project).unwrap(),"reopen").unwrap(),project);
    let prior=project.clone();
    for (x,y) in [(101,50),(50,101)] {
        assert!(project.apply_edit(EditOperation::SetCanvasFraming {settings:fill(x,y).framing}).is_err());
        assert_eq!(project,prior);
    }
}

#[test]
fn old_canvas_settings_decode_as_fit_without_changing_saved_geometry() {
    let mut project=ProjectManifest::new("old-framing",4.0,30);
    project.output_canvas.aspect=OutputAspect::Portrait;project.output_canvas.padding_percent=8;
    let mut value=serde_json::to_value(&project).unwrap();value["schema_version"]=24.into();
    value["output_canvas"].as_object_mut().unwrap().remove("framing");
    assert_eq!(decode_manifest(&serde_json::to_vec(&value).unwrap(),"old").unwrap(),project);
}
