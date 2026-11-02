use super::*;

pub(crate) fn samples()->Vec<(&'static str,Value)> {
    let mut v=vec![
        ("get_cleanup_candidates",json!({"track":"track-microphone","mode":"quiet_gaps","offset":0,"limit":5})),
        ("remove_cleanup_candidates",json!({"candidates":["quiet-test-1000-2000"]})),
        ("get_style_presets",json!({"offset":0,"limit":5})),
        ("apply_style_preset",json!({"id":"style-id"})),
        ("save_style_preset",json!({"name":"My channel","quality":"high"})),
        ("delete_style_preset",json!({"id":"style-id"})),
        ("inspect_visuals",json!({"clip":"clip-screen","start":"0","end":"1000000","frames":["0","500000"]})),
        ("set_timeline_pause",json!({"id":"pause","at":"1000000","duration":"1000000"})),
        ("remove_timeline_pause",json!({"id":"pause"})),
        ("transform_selection",json!({"ids":["clip-screen"],"mode":"move","delta_ticks":100000})),
        ("set_clip_speed",json!({"clip":"clip-screen","speed_milli":2000})),
        ("stitch_track",json!({"track":"track-screen"})),
        ("adjust_clip_edge",json!({"clip":"clip-screen","edge":"end","delta_ticks":-1000000})),
        ("move_audio_to_track",json!({"clip":"audio","track":"track-audio","at":"1000000"})),
        ("move_element_to_track",json!({"clip":"element","track":"track-stickers","at":"1000000"})),
        ("set_crop",json!({"clip":"clip-screen","left":100,"top":0,"right":100,"bottom":0})),
        ("set_visual",json!({"clip":"clip-screen","x_milli":0,"y_milli":0,"scale_milli":1000,"opacity_milli":1000})),
        ("set_scoped_adjustment",json!({"scope":{"track":"track-screen","clip":"clip-screen"},"property":"brightness","value":10})),
        ("reset_scoped_adjustments",json!({"track":"track-screen"})),
        ("set_filter_preset",json!({"scope":{"track":"track-screen"},"preset":"warm"})),
        ("set_transitions",json!({"track":"track-screen","kind":"fade","duration":"300000"})),
        ("set_blur_region",json!({"clip":"blur","x_milli":0,"y_milli":0,"width_milli":300,"height_milli":200,"strength_percent":60})),
        ("set_reels_layout",json!({"layout":"camera_top"})),
        ("set_canvas_background",json!({"mode":"blurred_video","blur_percent":50,"dim_percent":20})),
        ("set_canvas_pattern",json!({"asset":null,"size_percent":12,"spacing_percent":50})),
        ("set_canvas_framing",json!({"fit":"fill","x_percent":20,"y_percent":50})),
        ("set_canvas_follow",json!({"mode":"none","source_aspect_milli":1778})),
        ("set_caption_highlight",json!({"enabled":true,"color_rgb":16766720})),
        ("set_caption_timing",json!({"segment":"caption","start":"0","end":"1000000"})),
        ("update_caption",json!({"transcript":"t","segment":"caption","text":"Hello","start":"0","end":"1000000"})),
        ("set_element_design",json!({"alias":"title","at":"0","kind":"text","text":"Hello","color_rgb":16777215})),
        ("open_editor_workflow",json!({"action":"voiceover","script":"A short story.","engine":"voxcpm2","voice_mode":"controllable_cloning","guidance":"Warm storyteller"})),
    ];
    for name in ["get_links","get_pauses","get_filter_presets","get_caption_segments","get_narration_guides","get_element_designs","get_fonts"] {v.push((name,json!({"offset":0,"limit":5})));}
    for name in ["link_clips","unlink_clips","remove_selection"] {v.push((name,json!({"ids":["clip-screen","clip-audio"]})));}
    for name in ["duplicate_video","duplicate_audio","duplicate_element","trim_audio_to_video_end"] {v.push((name,json!({"clip":"clip-screen"})));}
    v
}

fn operation(name:&str,args:Value)->EditOperation {
    let Instruction::Edit(op)=instruction(validate_call(name,args).unwrap()).unwrap()else{panic!("not an edit")};op
}
#[test]
fn newer_tools_use_native_timing_and_leave_base_and_sources_unchanged() {
    let mut base=ProjectManifest::new("test",10.0,30);
    base.add_recording_track(TrackKind::Screen,"private.mp4");
    let mut p=base.clone();
    for (name,args) in [
        ("set_clip_speed",json!({"clip":"clip-screen","speed_milli":2000})),
        ("set_timeline_pause",json!({"id":"hold","at":"1000000","duration":"1000000"})),
        ("set_canvas_framing",json!({"fit":"fill","x_percent":30,"y_percent":50})),
        ("set_filter_preset",json!({"scope":{"track":"track-screen"},"preset":"warm"})),
        ("set_caption_highlight",json!({"enabled":true,"color_rgb":16711680})),
    ] {p.apply_edit(operation(name,args)).unwrap();}
    assert_eq!(base.duration_ticks,10_000_000);
    assert_eq!(p.duration_ticks,5_000_000);
    assert_eq!(p.pause_map().output_duration_ticks,6_000_000);
    assert_eq!(p.assets,base.assets);
    assert_eq!(p.video_adjustments,kelios_project::filter_presets::presets().iter().find(|p|p.id=="warm").unwrap().settings);
    p.validate().unwrap();
}
#[test]
fn workflows_are_prepared_only_and_reject_paths_wrong_targets_and_unrelated_settings() {
    let p=ProjectManifest::new("test",5.0,30);
    let parse=|v|{let ValidatedCall::OpenWorkflow(a)=validate_call("open_editor_workflow",v).unwrap()else{unreachable!()};a};
    let a=parse(json!({"action":"voiceover","script":"Hello","engine":"voxcpm2","voice_mode":"controllable_cloning"}));
    assert!(validate_workflow(&p,&a).is_ok());
    assert!(instruction(ValidatedCall::OpenWorkflow(a)).is_err());
    for v in [json!({"action":"export_audio"}),json!({"action":"voiceover","clip":"missing"}),json!({"action":"import_media","script":"not relevant"}),json!({"action":"voiceover","engine":"kokoro","voice_mode":"controllable_cloning"})] {
        assert!(validate_workflow(&p,&parse(v)).is_err());
    }
    for v in [json!({"action":"creator"}),json!({"action":"export_video","destination":"C:/secret"}),json!({"action":"voiceover","consent":true}),json!({"action":"voiceover","reference_path":"C:/secret.wav"}),json!({"action":"shell"})] {
        assert!(validate_call("open_editor_workflow",v).is_err());
    }
}
#[test]
fn metadata_reads_expose_new_settings_without_private_text_or_media_paths() {
    let mut p=ProjectManifest::new("Private title",5.0,30);
    p.add_recording_track(TrackKind::Screen,"private-path.mp4");
    p.apply_edit(EditOperation::AddCaption {start_ticks:0,end_ticks:1_000_000,text:"Private words".into()}).unwrap();
    for tool in ["get_project","get_clips","get_pauses","get_caption_segments","get_element_designs"] {
        let args=if tool=="get_project"{json!({})}else{json!({"offset":0,"limit":5})};
        let response=read(&p,validate_call(tool,args).unwrap(),&ReadPermission::default()).unwrap().to_string();
        for secret in ["Private title","Private words","private-path.mp4"] {assert!(!response.contains(secret),"{tool} leaked {secret}");}
    }
}

#[test]
fn narration_guides_match_the_timeline_after_trim_speed_and_move_and_redact_text() {
    let mut p=ProjectManifest::new("guide-test",10.0,30);
    p.assets.push(ProjectAsset{id:"voice".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,
        relative_path:"private-voice.wav".into(),duration_ticks:6_000_000,waveform:None});
    p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"voice".into(),timeline_start_ticks:1_000_000,as_element:false}).unwrap();
    let clip=p.tracks.iter_mut().flat_map(|t|&mut t.clips).find(|c|c.asset_id=="voice").unwrap();
    clip.source_start_ticks=500_000;clip.source_duration_ticks=Some(4_000_000);clip.duration_ticks=2_000_000;clip.speed_milli=2000;
    p.narration_guides.insert("voice".into(),vec![StoryCue{text:"PRIVATE first guide".into(),start_ticks:500_000,end_ticks:2_500_000},
        StoryCue{text:"PRIVATE second guide".into(),start_ticks:2_500_000,end_ticks:4_500_000}]);
    let original=p.clone();
    let args=||validate_call("get_narration_guides",json!({"offset":0,"limit":5})).unwrap();
    let redacted=read(&p,args(),&ReadPermission::default()).unwrap();
    assert_eq!(redacted["items"][0]["text"],Value::Null);assert!(!redacted.to_string().contains("PRIVATE"));
    assert!(!redacted.to_string().contains("private-voice.wav"));
    let visible=read(&p,args(),&ReadPermission{project_transcripts:true,transcript:None}).unwrap();
    assert_eq!(visible["clock"],"base_project");assert_eq!(visible["items"][0]["start_ticks"],"1000000");
    assert_eq!(visible["items"][0]["end_ticks"],"2000000");assert_eq!(visible["items"][1]["end_ticks"],"3000000");
    let page=read(&p,validate_call("get_narration_guides",json!({"offset":1,"limit":1})).unwrap(),&ReadPermission{project_transcripts:true,transcript:None}).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(),1);assert_eq!(page["items"][0],visible["items"][1]);assert_eq!(p,original);
}
