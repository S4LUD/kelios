use super::*;
use kelios_project::*;
use std::sync::atomic::{AtomicBool,AtomicU64};

fn event(at_ticks:u64,x:u16)->InteractionEvent {
    InteractionEvent {at_ticks,kind:InteractionKind::CursorMove,x,y:5000,cursor:CursorAppearance::Arrow}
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
