use super::*;
use kelios_project::{CanvasFit,CanvasFraming,CanvasBackgroundMode,CanvasAmbient,CanvasPattern,OutputAspect,ProjectAsset,EditOperation};

fn bands(root:&Path,vertical:bool)->PathBuf {
    let path=root.join(if vertical {"vertical.mp4"}else{"horizontal.mp4"});
    let input=if vertical {
        "color=lime:size=90x160:rate=10:duration=1,drawbox=x=0:y=0:w=90:h=54:color=red:t=fill,drawbox=x=0:y=107:w=90:h=53:color=blue:t=fill"
    } else {
        "color=lime:size=160x90:rate=10:duration=1,drawbox=x=0:y=0:w=54:h=90:color=red:t=fill,drawbox=x=107:y=0:w=53:h=90:color=blue:t=fill"
    };
    let result=ffmpeg_command().args(["-v","error","-f","lavfi","-i",input,"-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1",
        "-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"]).arg(&path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));path
}

fn export(root:&Path,project:&ProjectManifest,source:&Path,name:&str,extra:Vec<(String,PathBuf)>)->PathBuf {
    let output=root.join(name);let mut assets=extra;
    assets.extend([("asset-screen".into(),source.to_owned()),("asset-system_audio".into(),source.to_owned())]);
    export_editor_project(EditorExportRequest {project:project.clone(),assets,destination:output.clone(),quality:EditorExportQuality::Original},
        EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
    let probe=probe_media(&output).unwrap();assert!((probe.duration_s-1.0).abs()<0.11);assert!(probe.has_audio);output
}

fn frame(path:&Path)->Vec<u8> {
    let result=ffmpeg_command().args(["-v","error","-ss","0.4","-i"]).arg(path)
        .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
    assert!(result.status.success());result.stdout
}

fn audio(path:&Path)->Vec<u8> {
    let result=ffmpeg_command().args(["-v","error","-i"]).arg(path)
        .args(["-map","0:a:0","-f","f32le","-acodec","pcm_f32le","pipe:1"]).output().unwrap();
    assert!(result.status.success());result.stdout
}

#[test]
fn exported_fill_crops_center_and_both_edges_without_changing_audio_or_duration() {
    let root=tempfile::tempdir().unwrap();
    for vertical in [false,true] {
        let source=bands(root.path(),vertical);let original=std::fs::read(&source).unwrap();
        let mut project=ProjectManifest::new("fill",1.0,10);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.add_recording_track(TrackKind::SystemAudio,"screen.mp4");
        project.output_canvas.aspect=if vertical {OutputAspect::Wide}else{OutputAspect::Portrait};
        let size=if vertical {(90,160)}else{(160,90)};
        let dimensions=project.output_canvas.dimensions(size.0,size.1);
        let fit=export(root.path(),&project,&source,&format!("fit-{vertical}.mp4"),vec![]);
        let baseline_audio=audio(&fit);
        let tracks=project.tracks.clone();
        for (position,channel) in [(0,0),(50,1),(100,2)] {
            project.apply_edit(EditOperation::SetCanvasFraming {settings:CanvasFraming {fit:CanvasFit::Fill,
                x_percent:if vertical {50}else{position},y_percent:if vertical {position}else{50}}}).unwrap();
            let output=export(root.path(),&project,&source,&format!("fill-{vertical}-{position}.mp4"),vec![]);
            let probe=probe_media(&output).unwrap();assert_eq!((probe.width.unwrap(),probe.height.unwrap()),dimensions);
            let pixels=frame(&output);assert_eq!(pixels.len(),(dimensions.0*dimensions.1*3) as usize);
            // Corners AND center must be selected footage, not bars or stretched
            // remnants of the other two source bands.
            for (x,y) in [(10,10),(dimensions.0/2,dimensions.1/2),(dimensions.0-11,dimensions.1-11)] {
                let pixel=&pixels[((y*dimensions.0+x)*3) as usize..][..3];
                assert!(pixel[channel]>210,"{vertical}/{position} missing selected source band: {pixel:?}");
                assert!(pixel[(channel+1)%3]<35&&pixel[(channel+2)%3]<35);
            }
            assert_eq!(audio(&output),baseline_audio,"Canvas framing must not alter imported/recorded audio clocks");
            assert_eq!(project.tracks,tracks);
        }
        let fitted=frame(&fit);assert!(fitted[..3].iter().all(|channel|*channel<25),"Fit must retain its background bars");
        assert_eq!(std::fs::read(source).unwrap(),original);
    }
}

#[test]
fn fill_respects_padding_over_color_glass_and_image_pattern() {
    let root=tempfile::tempdir().unwrap();let source=bands(root.path(),false);
    let logo=root.path().join("logo.png");let mut image=tiny_skia::Pixmap::new(512,512).unwrap();
    image.fill(tiny_skia::Color::WHITE);image.save_png(&logo).unwrap();
    let mut project=ProjectManifest::new("padding",1.0,10);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");project.add_recording_track(TrackKind::SystemAudio,"screen.mp4");
    project.assets.push(ProjectAsset {id:"logo".into(),kind:AssetKind::Image,display_name:None,is_element:true,generated:false,
        relative_path:"logo.png".into(),duration_ticks:5_000_000,waveform:None});
    project.canvas_pattern=Some(CanvasPattern {asset_id:"logo".into(),size_percent:12,spacing_percent:0});
    project.output_canvas.aspect=OutputAspect::Portrait;project.output_canvas.padding_percent=10;
    project.output_canvas.background_rgb=0x0000ff;
    project.output_canvas.framing=CanvasFraming {fit:CanvasFit::Fill,..Default::default()};
    let dimensions=project.output_canvas.dimensions(160,90);
    for mode in [CanvasBackgroundMode::Color,CanvasBackgroundMode::BlurredVideo,CanvasBackgroundMode::ImagePattern] {
        project.output_canvas.ambient=CanvasAmbient {mode,blur_percent:0,dim_percent:50};
        let output=export(root.path(),&project,&source,&format!("padding-{mode:?}.mp4"),vec![("logo".into(),logo.clone())]);
        let pixels=frame(&output);let pixel=|x:u32,y:u32|&pixels[((y*dimensions.0+x)*3) as usize..][..3];
        let foreground=pixel(dimensions.0/2,dimensions.1/2);assert!(foreground[1]>210&&foreground[0]<25&&foreground[2]<25);
        let border=pixel(dimensions.0/2,4);
        match mode {
            CanvasBackgroundMode::Color=>assert!(border[2]>220&&border[0]<25),
            CanvasBackgroundMode::BlurredVideo=>assert!(border[1]>100&&border[1]<160&&border[0]<25),
            CanvasBackgroundMode::ImagePattern=>assert!(border.iter().all(|channel|*channel>220)),
            _=>unreachable!(),
        }
    }
}
