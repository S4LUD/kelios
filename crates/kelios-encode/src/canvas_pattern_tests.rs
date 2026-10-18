use super::*;
use kelios_project::{AssetKind, CanvasPattern, EditOperation, OutputAspect, ProjectAsset, TrackKind};
use std::{collections::HashMap, sync::atomic::{AtomicBool, AtomicU64}};

fn logo(path: &Path, width: u32, height: u32) {
    let mut image=tiny_skia::Pixmap::new(width,height).unwrap();
    let mut paint=tiny_skia::Paint::default();paint.set_color_rgba8(255,0,0,128);
    image.fill_rect(tiny_skia::Rect::from_xywh(width as f32/4.0,height as f32/4.0,width as f32/2.0,height as f32/2.0).unwrap(),
        &paint,tiny_skia::Transform::identity(),None);
    image.save_png(path).unwrap();
}

fn project() -> ProjectManifest {
    let mut project=ProjectManifest::new("pattern",1.0,10);
    project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.assets.push(ProjectAsset {id:"logo".into(),kind:AssetKind::Image,display_name:Some("logo.png".into()),
        is_element:true,generated:false,relative_path:"logo.png".into(),duration_ticks:5_000_000,waveform:None});
    project.apply_edit(EditOperation::SetCanvasPattern {settings:Some(CanvasPattern {asset_id:"logo".into(),size_percent:20,spacing_percent:50})}).unwrap();
    project
}

#[test]
fn normalization_preserves_alpha_aspect_and_original_file() {
    let root=tempfile::tempdir().unwrap();let source=root.path().join("wide.png");logo(&source,64,32);
    let original=std::fs::read(&source).unwrap();let destination=root.path().join("logo.png");
    normalize_canvas_pattern(&source,&destination).unwrap();
    let image=tiny_skia::Pixmap::load_png(&destination).unwrap();
    assert_eq!((image.width(),image.height()),(512,512));
    assert_eq!(image.pixel(256,0).unwrap().alpha(),0);
    assert!((i16::from(image.pixel(256,256).unwrap().alpha())-128).abs()<=1);
    assert_eq!(std::fs::read(&source).unwrap(),original);
    assert!(normalize_canvas_pattern(&source,&destination).is_err(),"Existing owned versions are immutable");
}

#[test]
fn normalization_rejects_bad_dimensions_and_corrupt_images() {
    let root=tempfile::tempdir().unwrap();
    for (width,height) in [(8,32),(4097,16)] {
        let source=root.path().join(format!("{width}.png"));logo(&source,width,height);
        assert!(normalize_canvas_pattern(&source,&root.path().join("out.png")).is_err());
    }
    let source=root.path().join("invalid.png");std::fs::write(&source,b"not an image").unwrap();
    assert!(normalize_canvas_pattern(&source,&root.path().join("out.png")).is_err());
}

#[test]
fn jpeg_webp_and_bmp_import_as_portable_png_tiles() {
    let root=tempfile::tempdir().unwrap();let original=root.path().join("source.png");logo(&original,64,64);
    for extension in ["jpg","webp","bmp"] {
        let source=root.path().join(format!("logo.{extension}"));
        let result=ffmpeg_command().args(["-v","error","-i"]).arg(&original)
            .args(["-frames:v","1"]).arg(&source).output().unwrap();
        assert!(result.status.success(),"{extension}: {}",String::from_utf8_lossy(&result.stderr));
        let before=std::fs::read(&source).unwrap();
        let destination=root.path().join(format!("{extension}-normalized.png"));
        normalize_canvas_pattern(&source,&destination).unwrap();
        let tile=tiny_skia::Pixmap::load_png(destination).unwrap();
        assert_eq!((tile.width(),tile.height()),(512,512));
        assert_eq!(std::fs::read(source).unwrap(),before);
        if extension=="webp" { assert!(tile.pixel(0,0).unwrap().alpha()<10,"WebP transparency must survive import"); }
    }
}

#[test]
fn raster_grid_repeats_alpha_over_base_color_with_exact_spacing() {
    let root=tempfile::tempdir().unwrap();let source=root.path().join("logo.png");logo(&source,512,512);
    let mut project=project();project.output_canvas.background_rgb=0x0000ff;
    let original=std::fs::read(&source).unwrap();
    let assets=HashMap::from([("logo".into(),source.clone())]);
    let output=prepare_pattern_background(&project,&assets,(100,200),root.path(),&AtomicBool::new(false)).unwrap().unwrap();
    let image=tiny_skia::Pixmap::load_png(output).unwrap();
    let center=image.pixel(15,15).unwrap();
    assert!((i16::from(center.red())-128).abs()<=2);
    assert!((i16::from(center.blue())-127).abs()<=2);
    assert_eq!(center,image.pixel(45,15).unwrap());
    assert_eq!(center,image.pixel(15,45).unwrap());
    assert_eq!(image.pixel(0,0).unwrap().blue(),255);
    assert_eq!(std::fs::read(source).unwrap(),original);
    assert!(prepare_pattern_background(&project,&assets,(100,200),root.path(),&AtomicBool::new(true)).is_err());
    assert!(prepare_pattern_background(&project,&HashMap::new(),(100,200),root.path(),&AtomicBool::new(false)).is_err());
}

#[test]
fn export_keeps_logo_pattern_static_and_video_audio_duration_unchanged() {
    let root=tempfile::tempdir().unwrap();let video=root.path().join("screen.mp4");
    let generated=ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=lime:size=160x90:rate=10:duration=1",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"])
        .arg(&video).output().unwrap();assert!(generated.status.success());
    let source=root.path().join("logo.png");logo(&source,512,512);
    let before=[std::fs::read(&video).unwrap(),std::fs::read(&source).unwrap()];
    let mut project=project();project.add_recording_track(TrackKind::SystemAudio,"screen.mp4");
    project.output_canvas.background_rgb=0x0000ff;
    for aspect in [OutputAspect::Portrait,OutputAspect::Square] {
        project.output_canvas.aspect=aspect;
        let dimensions=project.output_canvas.dimensions(160,90);
        let output=root.path().join(format!("{aspect:?}.mp4"));
        export_editor_project(EditorExportRequest {project:project.clone(),assets:vec![("asset-screen".into(),video.clone()),
            ("asset-system_audio".into(),video.clone()),("logo".into(),source.clone())],destination:output.clone(),quality:EditorExportQuality::Original},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();assert!(probe.has_audio);assert!((probe.duration_s-1.0).abs()<0.11);
        assert_eq!((probe.width.unwrap(),probe.height.unwrap()),dimensions);
        for time in [0.2,0.8] {
            let decoded=ffmpeg_command().args(["-v","error","-ss",&time.to_string(),"-i"]).arg(&output)
                .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
            assert!(decoded.status.success());
            let pixel=|x:usize,y:usize|&decoded.stdout[(y*dimensions.0 as usize+x)*3..][..3];
            let center=pixel(dimensions.0 as usize/2,dimensions.1 as usize/2);
            assert!(center[1]>200&&center[0]<25,"Pattern leaked into the video: {center:?}");
            let tile=pixel(24,24);assert!(tile[0]>90&&tile[2]>90&&tile[1]<30,"Alpha/logo missing: {tile:?}");
            let repeat=pixel(72,24);assert!(repeat[0]>90&&repeat[2]>90&&repeat[1]<30,"Repeated logo missing: {repeat:?}");
            assert!(pixel(2,2)[2]>220,"Base color missing");
        }
    }
    assert_eq!([std::fs::read(video).unwrap(),std::fs::read(source).unwrap()],before);
}
