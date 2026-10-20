use super::*;
use kelios_project::*;
use std::sync::atomic::{AtomicBool,AtomicU64};

#[test]
fn repaired_caret_ramps_export_the_same_continuous_source_motion_and_leave_audio_unchanged() {
    let root=tempfile::tempdir().unwrap();let source=root.path().join("gradient.mp4");
    let generated=ffmpeg_command().args(["-v","error","-f","lavfi","-i",
        "nullsrc=size=320x180:rate=30:duration=6,geq=r=255*X/W:g=0:b=255-255*X/W",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=6",
        "-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"])
        .arg(&source).output().unwrap();
    assert!(generated.status.success(),"{}",String::from_utf8_lossy(&generated.stderr));
    let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("caret-ramp-export",6.0,30);
    project.add_recording_track(TrackKind::Screen,"gradient.mp4");
    project.add_recording_track(TrackKind::Audio,"gradient.mp4");
    project.output_canvas.aspect=OutputAspect::Portrait;project.output_canvas.framing.fit=CanvasFit::Fill;
    project.interactions=(0..300).map(|index|InteractionEvent {at_ticks:index*20_000,
        kind:InteractionKind::CaretActivity,x:6040,y:8526,cursor:CursorAppearance::IBeam}).collect();
    // A first usable caret before 500 ms must still enable repair in export.
    for (at,x) in [(400_000,7200),(2_000_000,7800),(3_200_000,8400),(4_400_000,8000),(5_200_000,7600)] {
        let event=project.interactions.iter_mut().find(|event|event.at_ticks==at).unwrap();event.x=x;event.y=8040;
    }
    let assets=vec![("asset-screen".into(),source.clone()),("asset-audio".into(),source.clone())];
    let export=|project:&ProjectManifest,name:&str| {
        let output=root.path().join(name);
        export_editor_project(EditorExportRequest {project:project.clone(),assets:assets.clone(),destination:output.clone(),quality:EditorExportQuality::Original},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();output
    };
    project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:3000}).unwrap();
    let baseline=export(&project,"manual.mp4");
    let before=project.clone();
    project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode:CanvasFollowMode::Smart,source_aspect_milli:1778})}).unwrap();
    assert!(project.canvas_follow.as_ref().unwrap().caret_ramp_starts.contains(&400_000));
    let output=export(&project,"ramp.mp4");let probe=probe_media(&output).unwrap();
    let (width,height)=(probe.width.unwrap(),probe.height.unwrap());
    let extent=(9.0/16.0)/(320.0/180.0);
    for source_time in [1.3,1.9,2.7,5.6] {
        let time=source_time/3.0;let pixels=decode(&output,Some(time));
        let center=&pixels[((height/2*width+width/2)*3) as usize..][..3];
        // Seeking selects the next actual encoded frame, not arbitrary time.
        let frame_time=(time*30.0-1e-6).ceil()/30.0;
        let pan=project.canvas_follow_position_at((frame_time*1e6).round() as u64).unwrap().0;
        let expected=(255.0*(extent/2.0+(1.0-extent)*pan)).round();
        assert!((f64::from(center[0])-expected).abs()<9.0,
            "Exported ramp must agree with source-clock framing at {source_time}: {center:?}, expected {expected}");
    }
    assert_eq!(decode(&output,None),decode(&baseline,None),"Caret interpolation must not change imported audio");
    assert_eq!(project.interactions,before.interactions);assert_eq!(project.tracks,before.tracks);
    assert_eq!(project.duration_ticks,before.duration_ticks);assert_eq!(std::fs::read(source).unwrap(),original);
}

fn event(at_ticks:u64,x:u16)->InteractionEvent {
    InteractionEvent {at_ticks,kind:InteractionKind::CursorMove,x,y:5000,cursor:CursorAppearance::Arrow}
}

#[test]
fn portrait_fill_off_exports_a_fixed_crop_despite_a_saved_moving_zoom_plan() {
    let root=tempfile::tempdir().unwrap();let source=root.path().join("off-gradient.mp4");
    let generated=ffmpeg_command().args(["-v","error","-f","lavfi","-i",
        "nullsrc=size=160x90:rate=10:duration=6,geq=r=255*X/W:g=255*Y/H:b=255-255*X/W",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=6",
        "-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"]).arg(&source).output().unwrap();
    assert!(generated.status.success());let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("off-motion",6.0,10);
    project.add_recording_track(TrackKind::Screen,"off-gradient.mp4");
    project.add_recording_track(TrackKind::Audio,"off-gradient.mp4");
    project.interactions=vec![event(0,5000),InteractionEvent {kind:InteractionKind::Click,..event(1_000_000,2000)},
        InteractionEvent {kind:InteractionKind::Click,..event(3_000_000,8000)}];
    project.auto_zoom=AutoZoomPlan::generate(AutoZoomSettings::default(),&project.interactions,project.duration_ticks);
    let zoom=project.auto_zoom.clone().unwrap();
    assert!(zoom.transform_at(2_000_000).scale>1.1,"Fixture must contain actual automatic zoom");
    project.output_canvas.aspect=OutputAspect::Portrait;
    project.output_canvas.framing=CanvasFraming {fit:CanvasFit::Fill,x_percent:35,y_percent:70};
    let assets=vec![("asset-screen".into(),source.clone()),("asset-audio".into(),source.clone())];
    let export=|p:&ProjectManifest,name:&str| {
        let destination=root.path().join(name);
        export_editor_project(EditorExportRequest {project:p.clone(),assets:assets.clone(),destination:destination.clone(),quality:EditorExportQuality::Original},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();destination
    };
    for speed in [1000,3000] {
        project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:speed}).unwrap();
        project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode:CanvasFollowMode::Mouse,source_aspect_milli:1778})}).unwrap();
        let before=project.clone();
        project.apply_edit(EditOperation::SetCanvasFollow {settings:None}).unwrap();
        assert!(project.timeline_auto_zoom().is_none());assert_eq!(project.auto_zoom,Some(zoom.clone()));
        let mut manual=project.clone();manual.auto_zoom=None;
        let baseline=export(&manual,&format!("no-zoom-{speed}.mp4"));
        let off=export(&project,&format!("off-{speed}.mp4"));
        for source_time in [1.8,4.0] {
            let at=source_time*1000.0/f64::from(speed);
            assert_eq!(decode(&off,Some(at)),decode(&baseline,Some(at)),"Off must match a static manual crop");
        }
        assert_eq!(decode(&off,None),decode(&baseline,None));
        assert_eq!(project.tracks,before.tracks);assert_eq!(project.duration_ticks,before.duration_ticks);
        assert_eq!(project.interactions,before.interactions);
    }
    project.output_canvas.aspect=OutputAspect::Source;
    assert!(project.timeline_auto_zoom().is_some());
    assert_eq!(std::fs::read(source).unwrap(),original);
}

fn decode(path:&Path,time:Option<f64>)->Vec<u8> {
    let mut command=ffmpeg_command();command.args(["-v","error"]);
    if let Some(time)=time {command.args(["-ss",&time.to_string()]);}
    command.arg("-i").arg(path);
    if time.is_some() {command.args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]);}
    else {command.args(["-map","0:a:0","-f","f32le","-acodec","pcm_f32le","pipe:1"]);}
    let result=command.output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));result.stdout
}

#[test]
fn activity_crop_moves_in_export_at_project_speed_and_leaves_imports_and_audio_alone() {
    let root=tempfile::tempdir().unwrap();let source=root.path().join("source.mp4");
    let result=ffmpeg_command().args(["-v","error","-f","lavfi","-i",
        "color=lime:size=160x90:rate=10:duration=6,drawbox=x=0:y=0:w=54:h=90:color=red:t=fill,drawbox=x=107:y=0:w=53:h=90:color=blue:t=fill",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=6","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"])
        .arg(&source).output().unwrap();assert!(result.status.success());
    let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("follow-export",6.0,10);
    project.add_recording_track(TrackKind::Screen,"source.mp4");project.add_recording_track(TrackKind::SystemAudio,"source.mp4");
    project.interactions=vec![event(0,5000),event(1_000_000,1500),event(3_000_000,8500)];
    project.output_canvas.aspect=OutputAspect::Portrait;project.output_canvas.framing.fit=CanvasFit::Fill;
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:3_000_000}).unwrap();
    project.apply_edit(EditOperation::SetTransition {clip_id:"clip-screen".into(),transition:Some(ClipTransition {
        kind:TransitionKind::Fade,duration_ticks:800_000,inserted:false,speed_base_duration_ticks:Some(800_000)})}).unwrap();
    let mut external=project.assets[0].clone();external.id="external".into();external.relative_path="external.mp4".into();external.duration_ticks=1_000_000;
    project.assets.push(external);project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"external".into()}).unwrap();
    let assets=vec![("asset-screen".into(),source.clone()),("asset-system_audio".into(),source.clone()),("external".into(),source.clone())];
    let export=|project:&ProjectManifest,name:&str| {
        let output=root.path().join(name);
        export_editor_project(EditorExportRequest {project:project.clone(),assets:assets.clone(),destination:output.clone(),quality:EditorExportQuality::Original},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();output
    };
    for speed in [1000,2000,3000] {
        project.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:speed}).unwrap();
        project.apply_edit(EditOperation::SetCanvasFollow {settings:None}).unwrap();
        let baseline=export(&project,&format!("manual-{speed}.mp4"));
        let tracks=project.tracks.clone();let duration=project.duration_ticks;
        project.apply_edit(EditOperation::SetCanvasFollow {settings:Some(CanvasFollowSettings {mode:CanvasFollowMode::Mouse,source_aspect_milli:1778})}).unwrap();
        let output=export(&project,&format!("follow-{speed}.mp4"));
        assert_eq!(project.tracks,tracks);assert_eq!(project.duration_ticks,duration);
        let probe=probe_media(&output).unwrap();assert!((probe.duration_s-project.duration_seconds()).abs()<0.12);
        let scale=f64::from(speed)/1000.0;let width=probe.width.unwrap();let height=probe.height.unwrap();
        for (at,channel) in [(2.5,0),(4.8,2),(6.5,1)] {
            let pixels=decode(&output,Some(at/scale));assert_eq!(pixels.len(),(width*height*3) as usize);
            let center=&pixels[((height/2*width+width/2)*3) as usize..][..3];
            assert!(center[channel]>200&&center[(channel+1)%3]<40&&center[(channel+2)%3]<40,
                "Crop failed to follow source activity / isolate imported video at speed {speed}, time {at}: {center:?}");
        }
        assert_eq!(decode(&output,None),decode(&baseline,None),"Following must not seek, split, retime or alter audio");
    }
    assert_eq!(std::fs::read(source).unwrap(),original);
}
