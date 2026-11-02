use super::*;
#[test]
fn captions_follow_the_final_canvas_instead_of_the_cropped_source() {
    let root=Fixture::new();
    let source=root.video("caption-canvas.mp4","black","640x360",1.0,false);
    let mut project=ProjectManifest::new("caption-canvas",1.0,10);
    project.add_recording_track(TrackKind::Screen,"caption-canvas.mp4");
    project.apply_edit(EditOperation::AddCaption{start_ticks:0,end_ticks:1_000_000,
        text:"Canvas captions stay visible and wrap safely across portrait, square and padded video layouts.".into()}).unwrap();
    project.caption_style=CaptionStyle::Minimal;
    project.output_canvas.background_rgb=0;
    let mut portrait_bounds:Option<[f64;4]>=None;
    for (name,aspect,fit,padding,reels) in [
        ("landscape",OutputAspect::Source,CanvasFit::Fit,0,ReelsLayout::Standard),
        ("portrait-fit",OutputAspect::Portrait,CanvasFit::Fit,20,ReelsLayout::Standard),
        ("portrait-fill",OutputAspect::Portrait,CanvasFit::Fill,0,ReelsLayout::Standard),
        ("square",OutputAspect::Square,CanvasFit::Fill,20,ReelsLayout::Standard),
        ("reels",OutputAspect::Portrait,CanvasFit::Fill,0,ReelsLayout::CameraBottom),
    ] {
        project.output_canvas.aspect=aspect;project.output_canvas.framing.fit=fit;
        project.output_canvas.padding_percent=padding;project.output_canvas.reels=reels;
        let (width,height)=project.output_canvas.dimensions(640,360);
        let output=root.export(project.clone(),vec![("asset-screen".into(),source.clone())],&format!("{name}.mp4"));
        let pixels=frame(&output,0.5);
        assert_eq!(pixels.len(),width as usize*height as usize*3);
        let white=pixels.chunks_exact(3).enumerate().filter(|(_,pixel)|pixel.iter().all(|&value|value>180))
            .map(|(index,_)|(index%width as usize,index/width as usize)).collect::<Vec<_>>();
        assert!(white.len()>100,"{name}: caption is missing or cropped");
        let bounds=(white.iter().map(|p|p.0).min().unwrap(),white.iter().map(|p|p.1).min().unwrap(),
            white.iter().map(|p|p.0).max().unwrap(),white.iter().map(|p|p.1).max().unwrap());
        assert!(bounds.0 as f64>=f64::from(width)*0.06 && (bounds.2 as f64)<f64::from(width)*0.94,"{name}: horizontal safe area {bounds:?}");
        assert!(bounds.1 as f64>f64::from(height)*0.7 && (bounds.3 as f64)<f64::from(height)*0.97,"{name}: bottom safe area {bounds:?}");
        if aspect==OutputAspect::Portrait {
            // Padding can increase output resolution. Compare canvas-relative
            // geometry, allowing a few rasterization pixels at each size.
            let relative=[bounds.0 as f64/f64::from(width),bounds.1 as f64/f64::from(height),
                bounds.2 as f64/f64::from(width),bounds.3 as f64/f64::from(height)];
            if let Some(expected)=portrait_bounds {for (a,b) in relative.into_iter().zip(expected) {
                assert!((a-b).abs()<0.006,"{name}: caption framing changed: {relative:?} vs {expected:?}");
            }} else {portrait_bounds=Some(relative);}
        }
    }
}

#[test]
fn timeline_pauses_freeze_composed_frames_and_silence_all_audio_without_losing_the_tail() {
    let root=Fixture::new();let source=root.0.join("pause-source.mp4");
    assert!(ffmpeg_command().args(["-v","error","-y","-f","lavfi","-i","testsrc2=size=96x64:rate=10:duration=2",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=2","-c:v","libx264","-pix_fmt","yuv420p","-c:a","aac"])
        .arg(&source).status().unwrap().success());
    let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("pause-audit",2.0,10);
    project.add_recording_track(TrackKind::Screen,"pause-source.mp4");project.add_recording_track(TrackKind::SystemAudio,"pause-source.mp4");
    project.apply_edit(EditOperation::Split{clip_id:"clip-screen".into(),timeline_ticks:1_000_000}).unwrap();
    project.captions_enabled=true;
    project.transcripts.push(kelios_project::TranscriptTrack{id:"words".into(),language:"en".into(),source_track_id:None,
        segments:[("first",0,1_000_000,"First"),("second",1_000_000,2_000_000,"Second")].into_iter().map(|(id,start,end,text)|kelios_project::TranscriptSegment{
            id:id.into(),start_ticks:start,end_ticks:end,linked_media:false,words:vec![kelios_project::TranscriptWord{id:format!("{id}-word"),text:text.into(),start_ticks:start,end_ticks:end}]}).collect()});
    let assets=vec![("asset-screen".into(),source.clone()),("asset-system_audio".into(),source.clone())];
    let baseline=root.export(project.clone(),assets.clone(),"pause-baseline.mp4");
    let tracks=project.tracks.clone();
    for (id,at,duration) in [("start",0,200_000),("middle",1_000_000,500_000),("end",2_000_000,200_000)] {
        project.apply_edit(EditOperation::SetTimelinePause{pause:kelios_project::TimelinePause{id:id.into(),at_ticks:at,duration_ticks:duration}}).unwrap();
    }
    assert_eq!(project.tracks,tracks);
    let output=root.export(project,assets,"paused.mp4");assert!((probe_media(&output).unwrap().duration_s-2.9).abs()<0.06);
    let difference=|a:Vec<u8>,b:Vec<u8>|{assert_eq!(a.len(),b.len());a.iter().zip(b).map(|(a,b)|a.abs_diff(b) as f64).sum::<f64>()/a.len() as f64};
    assert!(difference(frame(&output,1.3),frame(&output,1.6))<1.5,"The whole composed frame, including captions, must stay frozen");
    assert!(difference(frame(&output,1.35),frame(&baseline,0.9))<5.0,"At a cut the outgoing frame and caption are retained");
    assert!(difference(frame(&output,1.8),frame(&baseline,1.1))<5.0,"Resume must return to the untouched project clock");
    let pcm=ffmpeg_command().args(["-v","error","-i"]).arg(&output).args(["-vn","-ar","48000","-ac","1","-f","f32le","-"]).output().unwrap();
    assert!(pcm.status.success());let samples=pcm.stdout.chunks_exact(4).map(|bytes|f32::from_le_bytes(bytes.try_into().unwrap()) as f64).collect::<Vec<_>>();
    let rms=|start:f64,end:f64|{let samples=&samples[(start*48_000.0) as usize..(end*48_000.0) as usize];(samples.iter().map(|sample|sample*sample).sum::<f64>()/samples.len() as f64).sqrt()};
    assert!(rms(0.04,0.16)<0.001&&rms(1.27,1.63)<0.001&&rms(2.74,2.86)<0.001,"Every hold must be silent");
    assert!(rms(0.4,0.8)>0.02&&rms(1.85,2.2)>0.02,"Real audio must resume on both sides of a hold");
    assert_eq!(std::fs::read(&source).unwrap(),original);
    let (mut images,image_assets)=imported_image_pair(&root,1);
    images.apply_edit(EditOperation::SetTimelinePause{pause:kelios_project::TimelinePause{id:"image-cut".into(),at_ticks:1_000_000,duration_ticks:500_000}}).unwrap();
    let images_output=root.export(images,image_assets,"image-pause.mp4");
    let probe=probe_media(&images_output).unwrap();assert!((probe.duration_s-2.5).abs()<0.06&&!probe.has_audio);
    let held=frame(&images_output,1.2);let resumed=frame(&images_output,1.6);
    assert!(held[0]>150&&held[2]<60&&resumed[2]>150&&resumed[0]<60,"Image holds keep the outgoing image and then show the next image");
}
#[test]
fn transparent_camera_recording_round_trips_alpha_and_exports_over_screen(){
    let root=Fixture::new();let (tx,rx)=crossbeam_channel::bounded(2);
    let encoder=spawn_encoder(EncodeConfig{width:32,height:32,fps:10,out_dir:root.0.clone(),recording_name:"camera".into(),format:OutputFormat::Webm,audio_pcm:None},rx);
    encoder.wait_until_ready(Duration::from_secs(10)).unwrap();
    let mut rgba=vec![0;32*32*4];for y in 8..24 {for x in 8..24 {rgba[(y*32+x)*4..][..4].copy_from_slice(&[0,0,255,if x<12 {128}else{255}]);}}
    for _ in 0..10 {tx.send(EncodedFrame{data:rgba.clone()}).unwrap();}drop(tx);
    let output=encoder.finalize().unwrap();assert_eq!(output.format,OutputFormat::Webm);assert_eq!(output.output_path.extension().unwrap(),"webm");
    assert!(probe_media(&output.output_path).unwrap().video_alpha_vp9);
    let decoded=ffmpeg_command().args(["-v","error","-c:v","libvpx-vp9","-i"]).arg(&output.output_path).args(["-frames:v","1","-f","rawvideo","-pix_fmt","bgra","-"]).output().unwrap();assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(),rgba.len());for (a,b) in decoded.stdout.chunks_exact(4).zip(rgba.chunks_exact(4)){
        // RGB/YUV conversion can round intermediate alpha by one code value;
        // fully transparent/opaque pixels must still remain exact.
        if b[3]==0 || b[3]==255 {assert_eq!(a[3],b[3],"Stored camera alpha changed");}
        else {assert!(a[3].abs_diff(b[3])<=1,"Stored soft alpha changed: {} -> {}",b[3],a[3]);}
    }
    let source=root.video("screen.mp4","blue","320x180",1.0,false);
    let mut project=ProjectManifest::new("avatar-alpha",1.0,10);project.add_recording_track(TrackKind::Screen,"screen.mp4");project.add_recording_track(TrackKind::Camera,"camera.webm");
    project.set_camera_mask(VisualMask::Circle);project.set_camera_composition(Some(CompositionRect{x_milli:250,y_milli:50,width_milli:500,height_milli:889}));
    let export=root.export(project,vec![("asset-screen".into(),source),("asset-camera".into(),output.output_path)],"with-alpha.mp4");
    let pixels=frame(&export,0.5);let transparent=pixel(&pixels,320,100,90);let opaque=pixel(&pixels,320,160,90);let soft=pixel(&pixels,320,130,90);
    assert!(transparent[2]>180 && transparent[0]<60,"Avatar padding must reveal screen, not black: {transparent:?}");
    assert!(opaque[0]>180 && opaque[2]<70,"Avatar must remain visible: {opaque:?}");
    assert!(soft[0]>70 && soft[2]>70,"Semitransparent edges must blend with screen: {soft:?}");
}
#[test]
fn region_blur_exports_only_the_selected_area_and_half_open_time_range() {
    let root=Fixture::new();
    let source=root.0.join("region-detail.mp4");
    let marker=root.0.join("blur.svg");
    assert!(ffmpeg_command().args(["-v","error","-y","-f","lavfi","-i","testsrc2=size=160x90:rate=10:duration=2","-c:v","libx264","-crf","0","-pix_fmt","yuv420p"]).arg(&source).status().unwrap().success());
    std::fs::write(&marker,r##"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90"><rect width="160" height="90" fill="#76849e"/></svg>"##).unwrap();
    let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("blur-audit",2.0,10);
    project.add_recording_track(TrackKind::Screen,"region-detail.mp4");
    let sharp=root.export(project.clone(),vec![("asset-screen".into(),source.clone())],"sharp.mp4");
    project.assets.push(kelios_project::ProjectAsset{id:"blur".into(),kind:AssetKind::Image,display_name:Some("Blur region".into()),is_element:true,generated:true,relative_path:"blur.svg".into(),duration_ticks:2_000_000,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"blur".into(),timeline_start_ticks:500_000,as_element:true}).unwrap();
    let clip=project.tracks.iter_mut().find(|t|t.kind==TrackKind::Stickers).unwrap().clips.first_mut().unwrap();
    clip.duration_ticks=700_000;
    clip.visual=VisualAdjustment{scale_milli:500,region_blur:Some(kelios_project::RegionBlur{height_milli:600,strength_percent:100}),..Default::default()};
    project.validate().unwrap();
    let assets=vec![("asset-screen".into(),source.clone()),("blur".into(),marker.clone())];
    let blurred=root.export(project.clone(),assets.clone(),"blurred.mp4");
    for (time,active) in [(0.4,false),(0.5,true),(1.1,true),(1.2,false)] {
        let a=frame(&sharp,time);let b=frame(&blurred,time);
        let mut inside=0.0;let mut outside=0.0;let mut ni=0;let mut no=0;
        for y in 0..90usize {for x in 0..160usize {for c in 0..3 {
            let delta=(f64::from(a[(y*160+x)*3+c])-f64::from(b[(y*160+x)*3+c])).abs();
            if (44..116).contains(&x)&&(22..68).contains(&y){inside+=delta;ni+=1;}else if x<30||x>130||y<10||y>80{outside+=delta;no+=1;}
        }}}
        inside/=f64::from(ni);outside/=f64::from(no);
        assert!(outside<6.0,"outside region changed at {time}: {outside}");
        if active {assert!(inside>6.0,"region was not blurred at {time}: {inside}");}else{assert!(inside<6.0,"blur leaked outside time interval at {time}: {inside}");}
    }
    project.tracks.iter_mut().find(|t|t.kind==TrackKind::Stickers).unwrap().muted=true;
    let muted=root.export(project,assets,"muted-blur.mp4");
    let a=frame(&sharp,0.7);let b=frame(&muted,0.7);
    let mae=a.iter().zip(b.iter()).map(|(a,b)|(f64::from(*a)-f64::from(*b)).abs()).sum::<f64>()/a.len() as f64;
    assert!(mae<6.0,"muted region must not render: {mae}");
    assert_eq!(std::fs::read(source).unwrap(),original);
}
#[path = "inserted_transition_export_tests.rs"]
mod inserted_transitions;
#[path = "continuous_transition_export_tests.rs"]
mod continuous_transitions;
use kelios_project::*;
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicU64},
};

#[test]
fn blank_projects_export_imported_images_without_a_recording() {
    let root=Fixture::new();
    let image=root.image("first-image.png","160x90");
    let original=std::fs::read(&image).unwrap();
    let mut project=ProjectManifest::blank("Image-first project");
    project.assets.push(ProjectAsset {id:"photo".into(),kind:AssetKind::Image,display_name:Some("Photo".into()),
        is_element:false,generated:false,relative_path:"first-image.png".into(),duration_ticks:400_000,waveform:None});
    project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"photo".into()}).unwrap();
    let output=root.export(project,vec![("photo".into(),image.clone())],"image-first.mp4");
    let probe=probe_media(&output).unwrap();
    assert_eq!((probe.width,probe.height),(Some(160),Some(90)));
    assert!((probe.duration_s-0.4).abs()<0.1);
    let pixels=frame(&output,0.1);
    let center=pixel(&pixels,160,80,45);
    assert!(center[0]>220&&center[2]<30,"Imported image is missing: {center:?}");
    assert_eq!(std::fs::read(image).unwrap(),original);
}

#[test]
fn blank_projects_export_audio_or_elements_without_any_visual_reference() {
    let root=Fixture::new();
    let tone=root.0.join("tone.wav");
    assert!(ffmpeg_command().args(["-v","error","-y","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=0.4"])
        .arg(&tone).status().unwrap().success());
    let image=root.image("element.png","160x90");
    for is_element in [false,true] {
        let mut project=ProjectManifest::blank("No recording");
        project.output_canvas.background_rgb=0x123456;
        project.assets.push(ProjectAsset {id:"first".into(),kind:if is_element {AssetKind::Image}else{AssetKind::Audio},
            display_name:Some("First asset".into()),is_element,generated:false,
            relative_path:if is_element {"element.png".into()}else{"tone.wav".into()},duration_ticks:400_000,waveform:None});
        project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"first".into(),timeline_start_ticks:0,as_element:is_element}).unwrap();
        assert!(project.canvas_reference_asset().is_none());
        let source=if is_element {image.clone()}else{tone.clone()};
        let output=root.0.join(format!("blank-{is_element}.mp4"));
        export_editor_project(EditorExportRequest {project,assets:vec![("first".into(),source)],destination:output.clone(),quality:EditorExportQuality::Standard},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();
        assert_eq!((probe.width,probe.height),(Some(1280),Some(720)));
        assert_eq!(probe.has_audio,!is_element);
        assert!((probe.duration_s-0.4).abs()<0.1);
        let pixels=frame(&output,0.1);
        let center=pixel(&pixels,1280,640,360);
        if is_element {assert!(center[0]>220&&center[2]<30,"Element must render without a recording: {center:?}");}
        else {assert!(center.iter().zip([0x12u8,0x34,0x56]).all(|(actual,expected)|actual.abs_diff(expected)<5),
            "Audio-only project must use the selected canvas color: {center:?}");}
    }
}

struct Fixture(PathBuf);

fn imported_image_pair(root:&Fixture,seconds:u64)->(ProjectManifest,Vec<(String,PathBuf)>) {
    let mut project=ProjectManifest::blank("image transitions");let mut assets=Vec::new();
    for color in ["red","blue"] {
        let path=root.0.join(format!("{color}.png"));
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i",&format!("color={color}:size=96x64"),"-frames:v","1"]).arg(&path).status().unwrap().success());
        project.assets.push(kelios_project::ProjectAsset {id:color.into(),kind:AssetKind::Image,display_name:None,
            relative_path:format!("{color}.png"),duration_ticks:seconds*1_000_000,is_element:false,generated:false,waveform:None});
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:color.into()}).unwrap();
        assets.push((color.into(),path));
    }
    (project,assets)
}

#[test]
fn imported_images_transition_in_the_exported_frames_without_changing_duration() {
    let root=Fixture::new();let (mut project,assets)=imported_image_pair(&root,2);
    let id=project.tracks[0].clips[0].id.clone();
    project.apply_edit(EditOperation::SetTransition {clip_id:id,transition:Some(kelios_project::ClipTransition {
        kind:kelios_project::TransitionKind::Fade,duration_ticks:1_000_000,inserted:false,speed_base_duration_ticks:None})}).unwrap();
    let output=root.export(project,assets,"image-transition.mp4");
    assert!((probe_media(&output).unwrap().duration_s-4.0).abs()<0.12);
    for (at,channel) in [(0.5,0),(3.5,2)] {
        let pixels=frame(&output,at);assert!(pixel(&pixels,96,48,32)[channel]>220);
    }
    let pixels=frame(&output,2.0);let mix=pixel(&pixels,96,48,32);
    assert!(mix[0]>55&&mix[2]>55&&mix[1]<20,"Images must actually blend at the cut: {mix:?}");
}

#[test]
fn smooth_blur_transition_diffuses_both_axes_and_restores_sharp_frames() {
    let root=Fixture::new();let image=root.0.join("blur-stripes.png");
    let raw=root.0.join("blur-stripes.ppm");let mut pixels=b"P6\n192 128\n255\n".to_vec();
    for y in 0..128 {for x in 0..192 {
        let value=if (if y<64 {x/4}else{y/4})%2==0 {0}else{255};pixels.extend_from_slice(&[value,value,value]);
    }}
    std::fs::write(&raw,pixels).unwrap();
    assert!(ffmpeg_command().args(["-v","error","-i"]).arg(raw).args(["-frames:v","1"]).arg(&image).status().unwrap().success());
    let mut project=ProjectManifest::blank("smooth blur");
    project.assets.push(kelios_project::ProjectAsset {id:"stripes".into(),kind:AssetKind::Image,display_name:None,
        relative_path:"blur-stripes.png".into(),duration_ticks:2_000_000,is_element:false,generated:false,waveform:None});
    for _ in 0..2 {project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"stripes".into()}).unwrap();}
    project.apply_edit(EditOperation::SetTransition {clip_id:project.tracks[0].clips[0].id.clone(),transition:Some(kelios_project::ClipTransition {
        kind:kelios_project::TransitionKind::Blur,duration_ticks:1_000_000,inserted:false,speed_base_duration_ticks:None})}).unwrap();
    let output=root.export(project,vec![("stripes".into(),image)],"smooth-blur.mp4");
    let contrast=|pixels:&[u8],top:usize| {
        let values=(top..top+32).flat_map(|y|(24..168).map(move |x|f64::from(pixel(pixels,192,x,y)[0]))).collect::<Vec<_>>();
        let mean=values.iter().sum::<f64>()/values.len() as f64;
        (values.iter().map(|value|(value-mean).powi(2)).sum::<f64>()/values.len() as f64).sqrt()
    };
    let before=frame(&output,0.5);let middle=frame(&output,2.0);let after=frame(&output,3.5);
    for top in [16,80] {
        assert!(contrast(&before,top)>100.0&&contrast(&after,top)>100.0,"Frames outside the blur must remain sharp");
        assert!(contrast(&middle,top)<18.0,"Dense blur must diffuse stripes on both axes, not make sparse repeated outlines: {}",contrast(&middle,top));
    }
    let entering=frame(&output,1.8);let leaving=frame(&output,2.2);
    for top in [16,80] {assert!((contrast(&entering,top)-contrast(&leaving,top)).abs()<8.0,"The blur envelope must be symmetric around the cut");}
    assert!((probe_media(&output).unwrap().duration_s-4.0).abs()<0.12);
}

#[test]
fn leading_and_internal_main_track_gaps_export_empty_while_audio_continues() {
    let root=Fixture::new();let (mut project,mut assets)=imported_image_pair(&root,1);
    let audio=root.0.join("tone.wav");
    assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=4"]).arg(&audio).status().unwrap().success());
    project.assets.push(kelios_project::ProjectAsset {id:"voice".into(),kind:AssetKind::Audio,display_name:None,
        relative_path:"tone.wav".into(),duration_ticks:4_000_000,is_element:false,generated:false,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"voice".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    let a=project.tracks[0].clips[0].id.clone();let b=project.tracks[0].clips[1].id.clone();
    project.apply_edit(EditOperation::Move {clip_id:b,delta_ticks:2_000_000}).unwrap();
    project.apply_edit(EditOperation::Move {clip_id:a,delta_ticks:1_000_000}).unwrap();
    assets.push(("voice".into(),audio));let output=root.export(project,assets,"gaps-and-audio.mp4");
    assert!((probe_media(&output).unwrap().duration_s-4.0).abs()<0.12);
    for at in [0.5,2.5] {
        let pixels=frame(&output,at);let empty=pixel(&pixels,96,48,32);
        assert!(empty.iter().all(|value|*value<25),"Gap must remain blank: {at} {empty:?}");
        assert!(rms(&output,at,0.2)>0.05,"Audio must keep its own timeline during a video gap");
    }
    for (at,channel) in [(1.5,0),(3.5,2)] {
        let pixels=frame(&output,at);assert!(pixel(&pixels,96,48,32)[channel]>220);
    }
}

#[test]
fn extended_main_image_is_held_until_its_new_end_in_export() {
    let root=Fixture::new();let video=root.video("before.mp4","blue","160x90",1.0,true);let photo=root.image("still.png","160x90");
    let original=std::fs::read(&photo).unwrap();let mut project=ProjectManifest::new("extended-still",1.0,10);
    project.add_recording_track(TrackKind::Screen,"before.mp4");project.add_recording_track(TrackKind::SystemAudio,"before.mp4");
    project.assets.push(ProjectAsset{id:"photo".into(),kind:AssetKind::Image,display_name:None,is_element:false,generated:false,relative_path:"still.png".into(),duration_ticks:1_000_000,waveform:None});
    project.apply_edit(EditOperation::AppendAssetToVideoTrack{asset_id:"photo".into()}).unwrap();
    let id=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.asset_id=="photo").unwrap().id.clone();
    project.apply_edit(EditOperation::TrimEnd{clip_id:id,delta_ticks:-2_000_000}).unwrap();
    let exported=root.export(project,vec![("asset-screen".into(),video.clone()),("asset-system_audio".into(),video),("photo".into(),photo.clone())],"extended.mp4");
    let probe=probe_media(&exported).unwrap();assert!((probe.duration_s-4.0).abs()<0.12);assert!(probe.has_audio);
    let pixels=frame(&exported,3.5);let center=pixel(&pixels,160,80,45);assert!(center[0]>220 && center[2]<30);
    assert_eq!(std::fs::read(photo).unwrap(),original);
}

#[test]
fn ambient_canvas_exports_follow_cuts_filters_and_audio_without_changing_foreground() {
    let root=Fixture::new();
    let red=root.video("ambient-red.mp4","red","160x90",1.0,true);
    let blue=root.video("ambient-blue.mp4","blue","160x90",1.0,false);
    let camera=root.video("ambient-camera.mp4","lime","160x90",2.0,false);
    let original=std::fs::read(&red).unwrap();
    let mut project=ProjectManifest::new("ambient",1.0,10);
    project.add_recording_track(TrackKind::Screen,"ambient-red.mp4");
    project.add_recording_track(TrackKind::SystemAudio,"ambient-red.mp4");
    project.assets.push(ProjectAsset {id:"blue".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:"ambient-blue.mp4".into(),duration_ticks:1_000_000,waveform:None});
    project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"blue".into()}).unwrap();
    project.add_recording_track(TrackKind::Camera,"ambient-camera.mp4");
    project.apply_edit(EditOperation::SetTransition {clip_id:"clip-screen".into(),transition:Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,kind:TransitionKind::Fade,duration_ticks:400_000})}).unwrap();
    project.output_canvas.aspect=OutputAspect::Portrait;
    let dims=project.output_canvas.dimensions(160,90);
    let assets=vec![("asset-screen".into(),red.clone()),("asset-system_audio".into(),red.clone()),("blue".into(),blue),("asset-camera".into(),camera)];
    for mode in [CanvasBackgroundMode::VideoFill,CanvasBackgroundMode::BlurredVideo] {
        project.output_canvas.ambient=CanvasAmbient {mode,blur_percent:40,dim_percent:25};
        let output=root.export(project.clone(),assets.clone(),&format!("ambient-{mode:?}.mp4"));
        let probe=probe_media(&output).unwrap();
        assert_eq!((probe.width.unwrap(),probe.height.unwrap()),dims);
        assert!(probe.has_audio);
        assert!((probe.duration_s-2.0).abs()<0.12);
        for (at,channel) in [(0.3,0),(1.7,2)] {
            let pixels=frame(&output,at);
            let foreground=pixel(&pixels,dims.0 as usize,dims.0 as usize/2,dims.1 as usize/2);
            let ambient=pixel(&pixels,dims.0 as usize,dims.0 as usize/2,10);
            assert!(foreground[channel]>210,"Foreground changed: {foreground:?}");
            assert!(ambient[channel]>140&&ambient[channel]<210,"Ambient did not follow cut/dimming: {ambient:?}");
            assert!(ambient[(channel+1)%3]<30);
        }
        let middle=frame(&output,1.0);
        let ambient=pixel(&middle,dims.0 as usize,dims.0 as usize/2,10);
        assert!(ambient[0]>35&&ambient[2]>35&&ambient[1]<25,"Ambient must follow the transition without repeating the green camera: {ambient:?}");
    }
    // A monochrome filter must affect the empty-space fill as well as the video.
    project.video_adjustments.saturation=-100;
    let output=root.export(project,assets,"ambient-mono.mp4");
    let pixels=frame(&output,0.3);
    let ambient=pixel(&pixels,dims.0 as usize,dims.0 as usize/2,10);
    assert!((i16::from(ambient[0])-i16::from(ambient[2])).abs()<8);
    assert_eq!(std::fs::read(red).unwrap(),original);
}

#[test]
fn ambient_blur_changes_only_the_fill_not_the_sharp_foreground() {
    let root=Fixture::new();
    let source=root.0.join("ambient-detail.mp4");
    let generated=ffmpeg_command().args(["-v","error","-y","-f","lavfi","-i","testsrc2=size=160x90:rate=10:duration=1","-c:v","libx264","-pix_fmt","yuv420p"]).arg(&source).output().unwrap();
    assert!(generated.status.success());
    let mut project=ProjectManifest::new("ambient-detail",1.0,10);
    project.add_recording_track(TrackKind::Screen,"ambient-detail.mp4");
    project.output_canvas.aspect=OutputAspect::Portrait;
    project.output_canvas.ambient=CanvasAmbient {mode:CanvasBackgroundMode::BlurredVideo,blur_percent:0,dim_percent:0};
    let dims=project.output_canvas.dimensions(160,90);
    let sharp=root.export(project.clone(),vec![("asset-screen".into(),source.clone())],"ambient-sharp.mp4");
    project.output_canvas.ambient.blur_percent=100;
    let blurred=root.export(project,vec![("asset-screen".into(),source)],"ambient-blurred.mp4");
    let a=frame(&sharp,0.3);let b=frame(&blurred,0.3);
    let width=dims.0 as usize;let center=dims.1 as usize/2;
    let foreground_error=(center-30..center+30).flat_map(|y|(10..width-10).map(move|x|(x,y)))
        .flat_map(|(x,y)|pixel(&a,width,x,y).iter().zip(pixel(&b,width,x,y)).map(|(a,b)|(f64::from(*a)-f64::from(*b)).abs())).sum::<f64>()/((width-20)*60*3) as f64;
    assert!(foreground_error<5.0,"Blur leaked into foreground: {foreground_error}");
    let energy=|pixels:&[u8]|(5..60).flat_map(|y|(5..width-6).map(move|x|(x,y)))
        .map(|(x,y)|pixel(pixels,width,x,y).iter().zip(pixel(pixels,width,x+1,y)).map(|(a,b)|(f64::from(*a)-f64::from(*b)).abs()).sum::<f64>()).sum::<f64>();
    assert!(energy(&b)<energy(&a)*0.8,"Blur must soften the actual exported background");
}

#[test]
fn every_transition_exports_distinct_pixels_without_retiming_or_source_mutation() {
    let root=Fixture::new();
    let mut sources=Vec::new();
    for (name,filter) in [("outgoing.mp4","null"),("incoming.mp4","hflip,negate")] {
        let path=root.0.join(name);
        let output=ffmpeg_command().args(["-v","error","-y","-f","lavfi","-i","testsrc2=size=96x64:rate=10:duration=1","-vf",filter,"-c:v","libx264","-pix_fmt","yuv420p"]).arg(&path).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        sources.push(path);
    }
    let originals=sources.iter().map(std::fs::read).collect::<Result<Vec<_>,_>>().unwrap();
    let audio=root.video("audio.mp4","black","96x64",2.0,true);
    let mut baseline=ProjectManifest::new("transition-catalog",1.0,10);
    baseline.add_recording_track(TrackKind::Screen,"outgoing.mp4");
    baseline.assets.push(ProjectAsset {id:"incoming".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:"incoming.mp4".into(),duration_ticks:1_000_000,waveform:None});
    baseline.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:"incoming".into()}).unwrap();
    baseline.add_recording_track(TrackKind::Microphone,"audio.mp4");
    let assets=vec![("asset-screen".into(),sources[0].clone()),("incoming".into(),sources[1].clone()),("asset-microphone".into(),audio)];
    let mut samples=Vec::<(TransitionKind,Vec<u8>)>::new();
    for kind in TransitionKind::ALL {
        let mut project=baseline.clone();
        project.apply_edit(EditOperation::SetTransitions {scope:TransitionEditScope::AllCuts {track_id:"track-screen".into()},transition:Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,kind,duration_ticks:400_000})}).unwrap();
        let output=root.export(project,assets.clone(),&format!("{}.mp4",kind.key()));
        assert!((probe_media(&output).unwrap().duration_s-2.0).abs()<0.12,"{} changed duration",kind.label());
        let middle=frame(&output,1.0);
        assert_eq!(middle.len(),96*64*3);
        if kind==TransitionKind::DipToBlack{assert!(middle.iter().all(|value|*value<12));}
        if kind==TransitionKind::WhiteFlash{assert!(middle.iter().all(|value|*value>240));}
        for (other,pixels) in &samples {assert_ne!(&middle,pixels,"{} silently duplicates {}",kind.label(),other.label());}
        samples.push((kind,middle));
        for time in [0.2,1.0,1.7]{assert!(rms(&output,time,0.1)>0.02,"{} lost audio at {time}",kind.label());}
        for (at,source) in [(0.2,&sources[0]),(1.7,&sources[1])]{
            let actual=frame(&output,at);let original=frame(source,if at<1.0{at}else{at-1.0});
            let error=actual.iter().zip(original).map(|(a,b)|f64::from(a.abs_diff(b))).sum::<f64>()/actual.len() as f64;
            assert!(error<12.0,"{} changed frames outside the transition: {error}",kind.label());
        }
    }
    for (path,bytes) in sources.iter().zip(originals){assert_eq!(std::fs::read(path).unwrap(),bytes);}
}

#[test]
fn scoped_clip_filter_renders_before_track_and_does_not_affect_other_clips() {
    let root=Fixture::new();
    let source=root.video("scope-color.mp4","0x806040","160x90",2.0,false);
    let original=std::fs::read(&source).unwrap();
    let mut project=ProjectManifest::new("scope-color",2.0,10);
    project.add_recording_track(TrackKind::Screen,"scope-color.mp4");
    project.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:1_000_000}).unwrap();
    let scope=VideoFilterScope::Clip {track_id:"track-screen".into(),clip_id:"clip-screen".into()};
    project.apply_edit(EditOperation::SetScopedVideoAdjustment {scope,property:VideoAdjustmentProperty::Warmth,value:60}).unwrap();
    project.apply_edit(EditOperation::SetVideoAdjustment {property:VideoAdjustmentProperty::Saturation,value:-40}).unwrap();
    let track=project.video_adjustments;
    let clip=project.clip_video_adjustments["clip-screen"];
    let source_pixels=frame(&source,0.5);
    let sample=pixel(&source_pixels,160,80,45).iter().map(|channel|f64::from(*channel)/255.0).collect::<Vec<_>>();
    let rgb=[sample[0],sample[1],sample[2]];
    let output=root.export(project,vec![("asset-screen".into(),source.clone())],"scope-render.mp4");
    for (at,expected) in [(0.5,track.color(clip.color(rgb))),(1.5,track.color(rgb))] {
        let decoded=frame(&output,at);
        let actual=pixel(&decoded,160,80,45);
        for (channel,expected) in actual.iter().zip(expected) {assert!((f64::from(*channel)-expected*255.0).abs()<9.0,"Wrong scoped filter order/ownership at {at}: {actual:?}, expected {expected}");}
    }
    assert_eq!(std::fs::read(source).unwrap(),original);
}

#[test]
fn scoped_all_cuts_export_preserves_timing_audio_and_both_boundaries() {
    let root=Fixture::new();
    let red=root.video("scoped-red.mp4","red","96x64",1.0,false);
    let blue=root.video("scoped-blue.mp4","blue","96x64",1.0,false);
    let audio=root.video("scoped-audio.mp4","black","96x64",3.0,true);
    let before=std::fs::read(&red).unwrap();
    let mut project=ProjectManifest::new("scoped-export",1.0,10);
    project.add_recording_track(TrackKind::Screen,"scoped-red.mp4");
    project.assets.push(ProjectAsset {id:"blue".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:"scoped-blue.mp4".into(),duration_ticks:1_000_000,waveform:None});
    for id in ["blue","asset-screen"] {project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:id.into()}).unwrap();}
    project.add_recording_track(TrackKind::SystemAudio,"scoped-audio.mp4");
    project.apply_edit(EditOperation::SetTransitions {
        scope:TransitionEditScope::AllCuts {track_id:"track-screen".into()},
        transition:Some(ClipTransition { speed_base_duration_ticks: None, inserted: false,kind:TransitionKind::Fade,duration_ticks:400_000}),
    }).unwrap();
    let output=root.export(project,vec![("asset-screen".into(),red.clone()),("blue".into(),blue),("asset-system_audio".into(),audio)],"scoped.mp4");
    let probe=probe_media(&output).unwrap();
    assert!((probe.duration_s-3.0).abs()<0.12);
    assert!(probe.has_audio);
    for at in [1.0,2.0] {
        let pixels=frame(&output,at);
        let center=pixel(&pixels,96,48,32);
        assert!(center[0]>50 && center[2]>50,"Missing scoped transition at {at}: {center:?}");
    }
    for at in [0.2,1.0,2.0,2.8] {assert!(rms(&output,at,0.1)>0.02);}
    assert_eq!(std::fs::read(red).unwrap(),before);
}

#[test]
fn all_export_qualities_are_watermark_free_and_preserve_originals() {
    let root=Fixture::new();
    let source=root.video("branding-source.mp4","blue","320x180",0.6,true);
    let before=std::fs::read(&source).unwrap();
    for (aspect,padding) in [(OutputAspect::Source,0),(OutputAspect::Square,10),(OutputAspect::Portrait,10)] {
        let mut project=ProjectManifest::new("branding",0.6,10);
        project.add_recording_track(TrackKind::Screen,"branding-source.mp4");
        project.add_recording_track(TrackKind::SystemAudio,"branding-source.mp4");
        project.output_canvas=OutputCanvas {aspect,padding_percent:padding,background_rgb:0x0000ff,..OutputCanvas::default()};
        for quality in [EditorExportQuality::FreeStandard,EditorExportQuality::Standard,EditorExportQuality::High,EditorExportQuality::Original] {
            let destination=root.0.join(format!("branding-{aspect:?}-{quality:?}.mp4"));
            export_editor_project(EditorExportRequest {
                project:project.clone(),assets:vec![("asset-screen".into(),source.clone()),("asset-system_audio".into(),source.clone())],
                destination:destination.clone(),quality,
            },EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
            let probe=probe_media(&destination).unwrap();
            assert!(probe.has_audio);
            assert!((probe.duration_s-0.6).abs()<0.11);
            let (width,height)=(probe.width.unwrap() as usize,probe.height.unwrap() as usize);
            for at in [0.0,0.5] {
                let decoded=frame(&destination,at);
                assert_eq!(decoded.len(),width*height*3);
                let mut bright=0;
                for y in 0..height { for x in 0..width {
                    let rgb=pixel(&decoded,width,x,y);
                    if rgb[0]>80 && rgb[1]>80 {
                        bright+=1;
                    }
                }}
                assert_eq!(bright,0,"{quality:?} must be watermark-free at {at}s in {aspect:?}");
            }
        }
    }
    assert_eq!(std::fs::read(source).unwrap(),before,"Branding must never modify originals");
}

#[test]
fn all_caption_styles_render_distinct_pixels_and_box_has_a_real_background() {
    let root=Fixture::new();
    let source=root.video("caption-source.mp4","0xC0C0C0","320x180",1.0,false);
    let mut project=ProjectManifest::new("styles",1.0,10);
    project.add_recording_track(TrackKind::Screen,"caption-source.mp4");
    project.captions_enabled=true;
    project.transcripts.push(kelios_project::TranscriptTrack {id:"captions".into(),language:"en".into(),source_track_id:None,segments:vec![kelios_project::TranscriptSegment {
        id:"caption".into(),start_ticks:200_000,end_ticks:800_000,linked_media:false,
        words:vec![kelios_project::TranscriptWord {id:"word".into(),text:"A caption with a visible background".into(),start_ticks:200_000,end_ticks:800_000}],
    }]});
    let mut darkness=Vec::new();
    for (style,name) in [(kelios_project::CaptionStyle::Box,"box"),(kelios_project::CaptionStyle::Outline,"outline"),(kelios_project::CaptionStyle::Minimal,"minimal")] {
        project.caption_style=style;
        let output=root.export(project.clone(),vec![("asset-screen".into(),source.clone())],&format!("{name}.mp4"));
        let active=frame(&output,0.5);
        let dark=active.chunks_exact(3).filter(|pixel|pixel.iter().all(|channel|*channel<100)).count();
        assert!(active.chunks_exact(3).any(|pixel|pixel.iter().all(|channel|*channel>220)),"{name}: missing text");
        let before=frame(&output,0.0);
        assert!(!before.chunks_exact(3).any(|pixel|pixel.iter().all(|channel|*channel<100)),"{name}: caption rendered outside its timing");
        darkness.push(dark);
    }
    assert!(darkness[0]>darkness[1]*3/2,"Box must cover more than glyph outlines: {darkness:?}");
    assert!(darkness[1]>darkness[2],"Outline and Minimal must differ: {darkness:?}");
}

#[test]
fn hidden_visual_tracks_do_not_leak_into_export() {
    let root=Fixture::new();
    let screen=root.video("black.mp4","black","320x180",1.0,false);
    let overlay=root.video("overlay.mp4","red","320x180",1.0,false);
    let camera=root.video("camera.mp4","blue","320x180",1.0,false);
    let mut project=ProjectManifest::new("hidden",1.0,10);
    project.add_recording_track(TrackKind::Screen,"black.mp4");
    element(&mut project,1000);
    project.tracks.iter_mut().find(|track|track.kind==TrackKind::Stickers).unwrap().muted=true;
    project.assets.push(kelios_project::ProjectAsset {id:"import".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:"overlay.mp4".into(),duration_ticks:1_000_000,waveform:None});
    project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"import".into(),timeline_start_ticks:0,as_element:false}).unwrap();
    project.tracks.iter_mut().find(|track|track.kind==TrackKind::Media).unwrap().muted=true;
    project.add_recording_track(TrackKind::Camera,"camera.mp4");
    project.tracks.iter_mut().find(|track|track.kind==TrackKind::Camera).unwrap().muted=true;
    let image=root.image("element.png","100x100");
    let element_id=project.tracks.iter().find(|track|track.kind==TrackKind::Stickers).unwrap().clips[0].asset_id.clone();
    let output=root.export(project,vec![("asset-screen".into(),screen),(element_id,image),("import".into(),overlay),("asset-camera".into(),camera)],"hidden.mp4");
    assert!(frame(&output,0.5).iter().all(|channel|*channel<12),"A muted visual track leaked into the output");
}

#[test]
fn chained_transitions_preserve_timeline_duration_and_audio() {
    let root=Fixture::new();
    let red=root.video("red.mp4","red","320x180",1.0,false);
    let mut project=ProjectManifest::new("transitions",1.0,10);
    project.add_recording_track(TrackKind::Screen,"red.mp4");
    let mut assets=vec![("asset-screen".into(),red)];
    for (id,color) in [("blue","blue"),("green","green"),("white","white")] {
        let path=root.video(&format!("{id}.mp4"),color,"320x180",1.0,false);
        project.assets.push(kelios_project::ProjectAsset {id:id.into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:format!("{id}.mp4"),duration_ticks:1_000_000,waveform:None});
        project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:id.into()}).unwrap();
        assets.push((id.into(),path));
    }
    for (index,kind) in [kelios_project::TransitionKind::Fade,kelios_project::TransitionKind::DipToBlack,kelios_project::TransitionKind::SlideLeft].into_iter().enumerate() {
        let id=project.tracks[0].clips[index].id.clone();
        project.apply_edit(EditOperation::SetTransition {clip_id:id,transition:Some(kelios_project::ClipTransition { speed_base_duration_ticks: None, inserted: false,kind,duration_ticks:400_000})}).unwrap();
    }
    let audio=root.video("tone.mp4","black","320x180",4.0,true);
    project.add_recording_track(TrackKind::Microphone,"tone.mp4");
    assets.push(("asset-microphone".into(),audio));
    let output=root.export(project,assets,"transitions.mp4");
    assert!((probe_media(&output).unwrap().duration_s-4.0).abs()<0.12);
    let fade=frame(&output,1.0);
    let center=pixel(&fade,320,160,90);
    assert!(center[0]>50 && center[2]>50,"Fade should blend red and blue: {center:?}");
    let dip=frame(&output,2.0);
    assert!(pixel(&dip,320,160,90).iter().all(|channel|*channel<35),"Dip must pass through black");
    let slide=frame(&output,3.0);
    assert!(slide.chunks_exact(3).any(|p|p[1]>70 && p[0]<30));
    assert!(slide.chunks_exact(3).any(|p|p.iter().all(|c|*c>200)),"Slide must show incoming and outgoing images");
    for time in [0.5,1.0,2.0,3.0,3.7] {assert!(rms(&output,time,0.1)>0.02,"Audio shifted or disappeared at {time}");}
}

#[test]
fn odd_frame_transitions_and_hard_cuts_do_not_accumulate_timing_drift() {
    let root=Fixture::new();
    let red=root.video("red.mp4","red","96x64",1.0,false);
    let blue=root.video("blue.mp4","blue","96x64",1.0,false);
    let mut project=ProjectManifest::new("odd-frame-transitions",1.0,10);
    project.add_recording_track(TrackKind::Screen,"red.mp4");
    project.assets.push(kelios_project::ProjectAsset {id:"blue".into(),kind:AssetKind::Video,display_name:None,is_element:false,generated:false,relative_path:"blue.mp4".into(),duration_ticks:1_000_000,waveform:None});
    for index in 1..20 {project.apply_edit(EditOperation::AppendAssetToVideoTrack {asset_id:if index%2==0 {"asset-screen"}else{"blue"}.into()}).unwrap();}
    for index in 0..19 {
        if index%3==0 {continue;}
        let id=project.tracks[0].clips[index].id.clone();
        let duration_ticks=if index%2==0 {300_000}else{50_000};
        project.apply_edit(EditOperation::SetTransition {clip_id:id,transition:Some(kelios_project::ClipTransition { speed_base_duration_ticks: None, inserted: false,kind:kelios_project::TransitionKind::Fade,duration_ticks})}).unwrap();
    }
    let output=root.export(project,vec![("asset-screen".into(),red),("blue".into(),blue)],"odd-transitions.mp4");
    assert!((probe_media(&output).unwrap().duration_s-20.0).abs()<0.12,"Transitions changed timeline length");
    for index in 0..20 {
        let pixels=frame(&output,index as f64+0.5);
        let center=pixel(&pixels,96,48,32);
        if index%2==0 {assert!(center[0]>220 && center[2]<20,"Clip {index} moved: {center:?}");}
        else {assert!(center[2]>220 && center[0]<20,"Clip {index} moved: {center:?}");}
    }
}

#[test]
fn exported_drag_selection_keeps_both_endpoints_visible_without_changing_source() {
    let fixture = Fixture::new();
    let source = fixture.0.join("drag-source.mp4");
    assert!(ffmpeg_command().args(["-v", "error", "-f", "lavfi", "-i", "color=blue:size=320x180:rate=30:duration=3",
        "-vf", "drawbox=x=24:y=12:w=16:h=16:color=yellow:t=fill,drawbox=x=280:y=154:w=16:h=16:color=red:t=fill",
        "-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p"]).arg(&source).status().unwrap().success());
    let original = std::fs::read(&source).unwrap();
    let mut project = ProjectManifest::new("drag-export", 3.0, 30);
    project.add_recording_track(TrackKind::Screen, "drag-source.mp4");
    project.interactions = [(100_000, InteractionKind::PointerDown, 1000, 1000),
        (500_000, InteractionKind::CursorMove, 5000, 5000),
        (900_000, InteractionKind::CursorMove, 9000, 9000),
        (2_000_000, InteractionKind::PointerUp, 9000, 9000)].into_iter()
        .map(|(at_ticks, kind, x, y)| InteractionEvent { at_ticks, kind, x, y, cursor: CursorAppearance::Arrow }).collect();
    project.auto_zoom = AutoZoomPlan::generate(Default::default(), &project.interactions, project.duration_ticks);
    let output = fixture.export(project, vec![("asset-screen".into(), source.clone())], "drag-output.mp4");
    let pixels = frame(&output, 1.5);
    let yellow = pixels.chunks_exact(3).filter(|p| p[0] > 180 && p[1] > 150 && p[2] < 80).count();
    let red = pixels.chunks_exact(3).filter(|p| p[0] > 180 && p[1] < 80 && p[2] < 80).count();
    assert!(yellow > 100 && red > 100, "selection endpoints were cropped: yellow={yellow}, red={red}");
    assert!((probe_media(&output).unwrap().duration_s - 3.0).abs() < 0.05);
    assert_eq!(std::fs::read(source).unwrap(), original);
}

#[test]
#[ignore = "explicit read-only recording qualification; requires KELIOS_TEST_ZOOM_MANIFEST and KELIOS_TEST_ZOOM_EXPORT"]
fn exports_existing_zoom_recording_without_changing_sources() {
    let manifest = PathBuf::from(std::env::var_os("KELIOS_TEST_ZOOM_MANIFEST").expect("manifest path"));
    let destination = PathBuf::from(std::env::var_os("KELIOS_TEST_ZOOM_EXPORT").expect("separate test destination"));
    let root = manifest.parent().unwrap();
    assert!(!destination.starts_with(root), "test output must be outside the original recording");
    let bytes = std::fs::read(&manifest).unwrap();
    let project = decode_manifest(&bytes, "test-existing").unwrap();
    assert_eq!(project.auto_zoom.as_ref().unwrap().algorithm_version, AUTO_ZOOM_ALGORITHM_VERSION);
    let assets: Vec<_> = project.assets.iter().map(|asset| (asset.id.clone(), root.join(&asset.relative_path))).collect();
    let originals: Vec<_> = assets.iter().map(|(_, path)| (path.clone(), std::fs::read(path).unwrap())).collect();
    let duration = project.duration_seconds();
    export_editor_project(EditorExportRequest { project, assets, destination: destination.clone(), quality: EditorExportQuality::Original },
        EditorExportControl { cancel: Arc::new(AtomicBool::new(false)), progress_milli: Arc::new(AtomicU64::new(0)) }).unwrap();
    assert!((probe_media(&destination).unwrap().duration_s - duration).abs() < 0.05);
    assert_eq!(std::fs::read(manifest).unwrap(), bytes);
    for (path, original) in originals { assert_eq!(std::fs::read(path).unwrap(), original); }
}

#[test]
fn deleting_ends_exports_only_retained_middle_without_blank_tail() {
    let fixture = Fixture::new();
    let source = fixture.video("screen.mp4", "blue", "160x90", 4.0, false);
    let original_bytes = std::fs::read(&source).unwrap();
    let mut project = ProjectManifest::new("retained-middle", 4.0, 30);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 1_000_000 }).unwrap();
    let middle = project.tracks[0].clips[1].id.clone();
    project.apply_edit(EditOperation::Split { clip_id: middle, timeline_ticks: 3_000_000 }).unwrap();
    let last = project.tracks[0].clips[2].id.clone();
    project.apply_edit(EditOperation::DeleteClip { clip_id: last }).unwrap();
    project.apply_edit(EditOperation::DeleteClip { clip_id: "clip-screen".into() }).unwrap();
    assert_eq!(project.duration_ticks, 2_000_000);
    let output = fixture.export(project, vec![("asset-screen".into(), source.clone())], "middle.mp4");
    assert!((probe_media(&output).unwrap().duration_s - 2.0).abs() < 0.1);
    assert!((probe_media(&source).unwrap().duration_s - 4.0).abs() < 0.1);
    assert_eq!(std::fs::read(source).unwrap(), original_bytes);
}

#[test]
fn edited_source_zoom_is_visible_after_cut_and_speed_change() {
    let fixture=Fixture::new();
    let source=fixture.0.join("zoom-source.mp4");
    assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=blue:size=320x180:rate=10:duration=4","-vf","drawbox=x=160:y=0:w=160:h=180:color=red:t=fill","-c:v","libx264","-crf","10","-pix_fmt","yuv420p"]).arg(&source).status().unwrap().success());
    let mut p=ProjectManifest::new("manual-zoom",4.0,10);
    p.add_recording_track(TrackKind::Screen,"zoom-source.mp4");
    p.apply_edit(EditOperation::SetZoomOverride {zoom:ZoomOverride {id:"z".into(),start_ticks:1_000_000,end_ticks:3_000_000,enter_ticks:100_000,exit_ticks:100_000,scale_milli:2000,focus_x:7500,focus_y:5000}}).unwrap();
    p.apply_edit(EditOperation::DeleteRange {start_ticks:0,end_ticks:500_000}).unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
    assert_eq!(p.timeline_auto_zoom().unwrap().transform_at(750_000).scale,2.0);
    let output=fixture.export(p,vec![("asset-screen".into(),source)],"source-zoom.mp4");
    let before=frame(&output,0.1);
    let during=frame(&output,0.75);
    assert!(pixel(&before,320,80,90)[2]>180,"unzoomed source must show blue left half");
    assert!(pixel(&during,320,80,90)[0]>180,"export did not apply source-clock zoom at the preview's hold time");
}

#[test]
fn edited_drawing_document_exports_without_modifying_original_sidecar() {
    let fixture=Fixture::new();
    let source=fixture.video("screen.mp4","black","320x180",4.0,false);
    let sidecar=fixture.0.join("annotations.json");
    let stroke=|color,y|AnnotationStroke {id:1,tool:AnnotationTool::Line,color,width_milli:60,points:vec![AnnotationPoint{x:1000,y},AnnotationPoint{x:9000,y}]};
    let original=AnnotationDocument {version:1,snapshots:vec![AnnotationSnapshot {at_ticks:0,view_box:AnnotationViewBox::default(),strokes:vec![stroke([255,0,0,255],2500)]}]};
    let bytes=serde_json::to_vec(&original).unwrap();
    std::fs::write(&sidecar,&bytes).unwrap();
    let mut p=ProjectManifest::new("edited-drawing",4.0,10);
    p.add_recording_track(TrackKind::Screen,"screen.mp4");
    p.add_recording_track(TrackKind::Annotations,"annotations.json");
    let edited=AnnotationDocument {version:1,snapshots:vec![
        AnnotationSnapshot {at_ticks:0,view_box:AnnotationViewBox::default(),strokes:vec![]},
        AnnotationSnapshot {at_ticks:1_000_000,view_box:AnnotationViewBox::default(),strokes:vec![stroke([0,255,0,255],7500)]},
        AnnotationSnapshot {at_ticks:3_000_000,view_box:AnnotationViewBox::default(),strokes:vec![]},
    ]};
    p.apply_edit(EditOperation::SetDrawingDocument {asset_id:"asset-annotations".into(),document:edited}).unwrap();
    p.apply_edit(EditOperation::DeleteRange {start_ticks:0,end_ticks:500_000}).unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
    let output=fixture.export(p.clone(),vec![("asset-screen".into(),source.clone()),("asset-annotations".into(),sidecar.clone())],"edited-drawing.mp4");
    assert!(pixel(&frame(&output,0.75),320,160,135)[1]>180,"edited green stroke missing from export");
    assert!(pixel(&frame(&output,0.75),320,160,45)[0]<30,"original red stroke incorrectly remained");
    assert!(pixel(&frame(&output,0.1),320,160,135)[1]<30,"drawing escaped source-clock range");
    p.apply_edit(EditOperation::ResetDrawingDocument {asset_id:"asset-annotations".into()}).unwrap();
    let reset=fixture.export(p,vec![("asset-screen".into(),source),("asset-annotations".into(),sidecar.clone())],"reset-drawing.mp4");
    assert!(pixel(&frame(&reset,0.75),320,160,45)[0]>180,"reset did not restore original drawing");
    assert_eq!(std::fs::read(sidecar).unwrap(),bytes);
}

#[test]
fn patched_camera_layout_and_mask_export_only_on_the_target_segment() {
    let fixture=Fixture::new();
    let source=fixture.video("screen.mp4","blue","320x180",4.0,false);
    let camera=fixture.video("camera.mp4","red","100x100",4.0,false);
    let mut p=ProjectManifest::new("camera-patch",4.0,10);
    p.add_recording_track(TrackKind::Screen,"screen.mp4");
    p.add_recording_track(TrackKind::Camera,"camera.mp4");
    p.apply_edit(EditOperation::Split {clip_id:"clip-camera".into(),timeline_ticks:2_000_000}).unwrap();
    p.apply_edit(EditOperation::PatchCameraLayout {clip_id:"clip-camera".into(),mask:Some(VisualMask::Circle),composition:Some(CompositionRect {x_milli:100,y_milli:100,width_milli:300,height_milli:533})}).unwrap();
    p.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
    let output=fixture.export(p,vec![("asset-screen".into(),source),("asset-camera".into(),camera)],"patched-camera.mp4");
    let first=frame(&output,0.5);
    let second=frame(&output,1.5);
    assert!(pixel(&first,320,80,66)[0]>180,"patched camera center missing");
    assert!(pixel(&first,320,34,20)[0]<30,"circle mask corner was not removed");
    assert!(pixel(&second,320,80,66)[0]<30,"patch leaked to the next camera segment");
    assert!(pixel(&second,320,290,150)[0]>180,"next camera segment lost its original placement");
}

#[test]
fn canvas_exports_preserve_source_pixel_geometry_and_detail() {
    let fixture = Fixture::new();
    let source = fixture.0.join("detail.mp4");
    assert!(ffmpeg_command().args([
        "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=10:duration=1",
        "-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p",
    ]).arg(&source).status().unwrap().success());
    let original = frame(&source, 0.0);
    for aspect in [OutputAspect::Source, OutputAspect::Square, OutputAspect::Portrait] {
        for padding_percent in [0, 10, 20] {
            let mut project = ProjectManifest::new("canvas-detail", 1.0, 10);
            project.add_recording_track(TrackKind::Screen, "detail.mp4");
            project.output_canvas = OutputCanvas { aspect, padding_percent, ..OutputCanvas::default() };
            let (width, height) = project.output_canvas.dimensions(320, 180);
            let output = fixture.export(project, vec![("asset-screen".into(), source.clone())],
                &format!("{aspect:?}-{padding_percent}.mp4"));
            let probe = probe_media(&output).unwrap();
            assert_eq!((probe.width, probe.height), (Some(width), Some(height)));
            let exported = frame(&output, 0.0);
            // H.264 4:2:0 padding aligns the source origin to a chroma pixel.
            let x_offset = ((width - 320) / 2 & !1) as usize;
            let y_offset = ((height - 180) / 2 & !1) as usize;
            let mut error = 0u64;
            for y in 0..180usize {
                for x in 0..320usize {
                    for (a, b) in pixel(&original, 320, x, y).iter()
                        .zip(pixel(&exported, width as usize, x + x_offset, y + y_offset)) {
                        error += u64::from(a.abs_diff(*b));
                    }
                }
            }
            let mean_error = error as f64 / (320.0 * 180.0 * 3.0);
            assert!(mean_error < 5.0, "{aspect:?}, padding {padding_percent}: pixel error {mean_error}");
        }
    }
}
impl Fixture {
    fn new() -> Self {
        let root=tempfile::Builder::new().prefix(&format!("kelios-export-audit-{}-",std::process::id())).tempdir().unwrap().keep();
        Self(root)
    }
    fn video(&self, name: &str, color: &str, size: &str, duration: f64, sound: bool) -> PathBuf {
        let path = self.0.join(name);
        let mut command = ffmpeg_command();
        command.args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            &format!("color={color}:size={size}:rate=10:duration={duration}"),
        ]);
        if sound {
            command.args([
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:sample_rate=48000:duration={duration}"),
                "-c:a",
                "aac",
            ]);
        }
        assert!(
            command
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        path
    }
    fn image(&self, name: &str, size: &str) -> PathBuf {
        let path = self.0.join(name);
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=red:size={size}"),
                    "-frames:v",
                    "1"
                ])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        path
    }
    fn export(
        &self,
        project: ProjectManifest,
        assets: Vec<(String, PathBuf)>,
        name: &str,
    ) -> PathBuf {
        let path = self.0.join(name);
        export_editor_project(
            EditorExportRequest {
                project,
                assets,
                destination: path.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        assert!(
            self.0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("kelios-export-audit-")
        );
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn frame(path: &Path, time: f64) -> Vec<u8> {
    let output = ffmpeg_command()
        .args(["-v", "error", "-ss", &time.to_string(), "-i"])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> &[u8] {
    &frame[(y * width + x) * 3..(y * width + x) * 3 + 3]
}
fn rms(path: &Path, start: f64, duration: f64) -> f64 {
    let output = ffmpeg_command()
        .args(["-v", "error", "-ss", &start.to_string(), "-i"])
        .arg(path)
        .args([
            "-t",
            &duration.to_string(),
            "-f",
            "f32le",
            "-ac",
            "1",
            "-ar",
            "48000",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let samples: Vec<_> = output
        .stdout
        .chunks_exact(4)
        .map(|v| f64::from(f32::from_le_bytes(v.try_into().unwrap())))
        .collect();
    assert!(!samples.is_empty());
    (samples.iter().map(|v| v * v).sum::<f64>() / samples.len() as f64).sqrt()
}
fn element(project: &mut ProjectManifest, size_scale: u16) {
    project.assets.push(ProjectAsset {
        id: "asset-element".into(),
        kind: AssetKind::Image,
        display_name: Some("Shape".into()),
        is_element: true,
        generated: true,
        relative_path: "element.png".into(),
        duration_ticks: project.duration_ticks,
        waveform: None,
    });
    project
        .apply_edit(EditOperation::AddAssetToTimeline {
            asset_id: "asset-element".into(),
            timeline_start_ticks: 0,
            as_element: true,
        })
        .unwrap();
    project
        .tracks
        .iter_mut()
        .find(|track| track.kind == TrackKind::Stickers)
        .unwrap()
        .clips[0]
        .visual
        .scale_milli = size_scale;
}

#[test]
fn legacy_camera_without_layout_is_visible_and_keeps_circle_mask() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "320x180", 1.0, false);
    let camera = root.video("camera.mp4", "red", "80x80", 1.0, false);
    let mut project = ProjectManifest::new("legacy-camera", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Camera, "camera.mp4");
    project.set_camera_mask(VisualMask::Circle);
    assert!(project.tracks[1].clips[0].visual.composition.is_none());
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-camera".into(), camera),
        ],
        "edited.mp4",
    );
    let pixels = frame(&output, 0.4);
    assert!(
        pixel(&pixels, 320, 291, 154)[0] > 180,
        "Legacy camera must not disappear"
    );
    assert!(
        pixel(&pixels, 320, 271, 134)[0] < 60,
        "Circle corners must stay transparent"
    );
}

#[test]
fn rotated_element_keeps_the_top_tip_instead_of_clipping_to_wrong_bounds() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "300x180", 1.0, false);
    let image = root.image("element.png", "100x60");
    let mut project = ProjectManifest::new("rotation-bounds", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    element(&mut project, 334);
    project.tracks[1].clips[0].visual.rotation_milli_degrees = 45_000;
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-element".into(), image),
        ],
        "edited.mp4",
    );
    assert!(
        pixel(&frame(&output, 0.4), 300, 136, 40)[0] > 150,
        "Rotated shape tip was clipped"
    );
}

#[test]
fn cursor_is_composited_above_an_opaque_element() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "320x180", 1.0, false);
    let image = root.image("element.png", "320x180");
    let mut project = ProjectManifest::new("cursor-order", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.pointer_overlay = true;
    project.interactions.push(InteractionEvent {
        at_ticks: 0,
        kind: InteractionKind::CursorMove,
        x: 5000,
        y: 5000,
        cursor: CursorAppearance::Arrow,
    });
    element(&mut project, 1000);
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-element".into(), image),
        ],
        "edited.mp4",
    );
    let pixels = frame(&output, 0.4);
    let white = (80..125)
        .flat_map(|y| (145..200).map(move |x| (x, y)))
        .filter(|(x, y)| pixel(&pixels, 320, *x, *y).iter().all(|v| *v > 190))
        .count();
    assert!(white > 5, "Cursor was hidden under the opaque element");
}

#[test]
fn square_element_scale_and_crop_preserve_the_preview_width_and_anchor() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "320x180", 1.0, false);
    let image = root.image("element.png", "100x100");
    let mut project = ProjectManifest::new("element-size", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    element(&mut project, 350);
    let baseline = root.export(
        project.clone(),
        vec![
            ("asset-screen".into(), screen.clone()),
            ("asset-element".into(), image.clone()),
        ],
        "size.mp4",
    );
    assert!(
        pixel(&frame(&baseline, 0.4), 320, 110, 90)[0] > 180,
        "Square must be 35% of frame width, not fitted to 35% of frame height"
    );
    project.tracks[1].clips[0].visual.crop_left = 5000;
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-element".into(), image),
        ],
        "crop.mp4",
    );
    let pixels = frame(&output, 0.4);
    assert!(
        pixel(&pixels, 320, 140, 90)[0] < 30,
        "Crop must remove pixels without recentering or zooming the element"
    );
    assert!(pixel(&pixels, 320, 200, 90)[0] > 180);
}

#[test]
fn a_still_image_can_be_the_first_remaining_clip_without_losing_source_framing() {
    let root = Fixture::new(); let screen = root.video("screen.mp4","black","320x180",1.0,false);
    let image = root.image("element.png","100x100");
    let mut project = ProjectManifest::new("image-first",1.0,10); project.add_recording_track(TrackKind::Screen,"screen.mp4");
    project.assets.push(ProjectAsset { id:"image".into(),kind:AssetKind::Image,display_name:Some("image.png".into()),is_element:false,
        generated:false,relative_path:"element.png".into(),duration_ticks:1_000_000,waveform:None });
    project.apply_edit(EditOperation::AppendAssetToVideoTrack { asset_id:"image".into() }).unwrap();
    project.apply_edit(EditOperation::DeleteClip { clip_id:"clip-screen".into() }).unwrap();
    let output = root.export(project,vec![("asset-screen".into(),screen),("image".into(),image)],"image-first.mp4");
    let probe = probe_media(&output).unwrap(); assert_eq!((probe.width,probe.height),(Some(320),Some(180)));
    assert!(pixel(&frame(&output,0.8),320,160,90)[0]>180,"Still image must remain visible for its full clip duration");
}

#[test]
fn downscaled_export_scales_cursor_pixels_from_source_resolution() {
    let root = Fixture::new();
    let mut project = ProjectManifest::new("cursor-resolution", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.pointer_overlay = true;
    project.interactions.push(InteractionEvent {
        at_ticks: 0,
        kind: InteractionKind::CursorMove,
        x: 5000,
        y: 5000,
        cursor: CursorAppearance::Arrow,
    });
    let assets = HashMap::from([("asset-screen".into(), PathBuf::from("screen.mp4"))]);
    let (_, graph, _, _) = super::editor_export_graph::build_export_graph(
        super::editor_export_graph::ExportGraphContext {
            project: &project,
            assets: &assets,
            size: (960, 540),
            source_size: (1920, 1080),
            fps: 10.0,
            generated_assets: &root.0,
            cancel: &AtomicBool::new(false),
            progress_milli: &AtomicU64::new(0),
        },
    )
    .unwrap();
    assert!(graph.contains("32*0.500000000*"));
}

#[test]
fn drawings_follow_different_visual_adjustments_on_each_side_of_a_cut() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "320x180", 2.0, false);
    let path = root.0.join("annotations.json");
    let document = AnnotationDocument {
        version: 1,
        snapshots: vec![AnnotationSnapshot {
            at_ticks: 0,
            view_box: AnnotationViewBox::default(),
            strokes: vec![AnnotationStroke {
                id: 1,
                tool: AnnotationTool::Line,
                color: [255, 0, 0, 255],
                width_milli: 100,
                points: vec![
                    AnnotationPoint { x: 1000, y: 5000 },
                    AnnotationPoint { x: 9000, y: 5000 },
                ],
            }],
        }],
    };
    std::fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    let mut project = ProjectManifest::new("drawing-cut", 2.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Annotations, "annotations.json");
    project
        .apply_edit(EditOperation::Split {
            clip_id: "clip-screen".into(),
            timeline_ticks: 1_000_000,
        })
        .unwrap();
    project.tracks[0].clips[0].visual = VisualAdjustment {
        crop_left: 5000,
        scale_milli: 500,
        position_y_milli: 200,
        opacity_milli: 500,
        ..Default::default()
    };
    project.tracks[0].clips[1].visual.position_x_milli = 250;
    let diagnosis = HashMap::from([
        ("asset-screen".into(), screen.clone()),
        ("asset-annotations".into(), path.clone()),
    ]);
    super::editor_annotation_export::prepare_annotation_input(
        &project,
        &diagnosis,
        320,
        180,
        &root.0,
        &AtomicBool::new(false),
        &AtomicU64::new(0),
    )
    .unwrap();
    let raw_png = root.0.join("annotation-000000.png");
    let raw = ffmpeg_command()
        .args(["-v", "error", "-i"])
        .arg(&raw_png)
        .args([
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .output()
        .unwrap();
    let rgba = &raw.stdout[(126 * 320 + 190) * 4..(126 * 320 + 190) * 4 + 4];
    assert_eq!(
        rgba,
        &[255, 0, 0, 128],
        "Intermediate drawing must use straight alpha at the requested opacity"
    );
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-annotations".into(), path),
        ],
        "drawn.mp4",
    );
    let first = frame(&output, 0.4);
    let second = frame(&output, 1.4);
    let dimmed = pixel(&first, 320, 190, 126)[0];
    assert!(
        dimmed > 90 && dimmed < 180,
        "First clip drawing lost its transformed position/opacity: red={dimmed}"
    );
    assert!(
        pixel(&first, 320, 130, 126)[0] < 30,
        "Cropped drawing pixels remained visible"
    );
    assert!(
        pixel(&second, 320, 160, 90)[0] > 180,
        "Drawing did not change at the cut boundary"
    );
    assert!(
        pixel(&second, 320, 190, 126)[0] < 30,
        "Old drawing position survived the cut"
    );
}

#[test]
fn imported_video_sound_follows_the_video_after_a_speed_change() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "320x180", 1.0, false);
    let imported = root.video("import.mp4", "red", "320x180", 1.0, true);
    let mut project = ProjectManifest::new("import-sound", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.assets.push(ProjectAsset {
        id: "asset-import".into(),
        kind: AssetKind::Video,
        display_name: Some("import.mp4".into()),
        is_element: false,
        generated: false,
        relative_path: "import.mp4".into(),
        duration_ticks: 1_000_000,
        waveform: None,
    });
    project.register_imported_video_audio("asset-import", None);
    let audio_id = project
        .imported_video_audio_asset("asset-import")
        .unwrap()
        .id
        .clone();
    project
        .apply_edit(EditOperation::AppendAssetToVideoTrack {
            asset_id: "asset-import".into(),
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 2000,
        })
        .unwrap();
    assert_eq!(project.audio_clips().len(), 1);
    assert_eq!(project.audio_clips()[0].1.timeline_start_ticks, 500_000);
    assert_eq!(project.audio_clips()[0].1.duration_ticks, 500_000);
    assert!(rms(&imported, 0.1, 0.5) > 0.05);
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-import".into(), imported.clone()),
            (audio_id, imported),
        ],
        "edited.mp4",
    );
    assert!(probe_media(&output).unwrap().has_audio);
    let sound = rms(&output, 0.6, 0.3);
    assert!(
        sound > 0.05,
        "Imported soundtrack is missing: RMS={sound}, whole={}, start={}, late={}",
        rms(&output, 0.0, 1.0),
        rms(&output, 0.0, 0.4),
        rms(&output, 0.8, 0.1)
    );
    assert!(
        rms(&output, 0.1, 0.2) < 0.005,
        "Imported soundtrack played before its owning clip"
    );
}

#[test]
fn mixed_audio_is_not_automatically_attenuated_and_two_hundred_percent_gain_works() {
    let root = Fixture::new();
    let screen = root.video("screen.mp4", "black", "160x90", 1.0, false);
    let audio = root.0.join("tone.wav");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=1"
            ])
            .arg(&audio)
            .status()
            .unwrap()
            .success()
    );
    let mut project = ProjectManifest::new("audio-mix", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4");
    project.add_recording_track(TrackKind::Microphone, "tone.wav");
    let baseline = root.export(
        project.clone(),
        vec![
            ("asset-screen".into(), screen.clone()),
            ("asset-microphone".into(), audio.clone()),
        ],
        "baseline.mp4",
    );
    let baseline_rms = rms(&baseline, 0.2, 0.5);
    project.tracks[1].clips[0].audio.gain_milli = 2000;
    let gain = root.export(
        project.clone(),
        vec![
            ("asset-screen".into(), screen.clone()),
            ("asset-microphone".into(), audio.clone()),
        ],
        "gain.mp4",
    );
    assert!((rms(&gain, 0.2, 0.5) / baseline_rms - 2.0).abs() < 0.15);
    project.tracks[1].clips[0].audio.gain_milli = 1000;
    project.add_recording_track(TrackKind::SystemAudio, "tone.wav");
    let mixed = root.export(
        project,
        vec![
            ("asset-screen".into(), screen),
            ("asset-microphone".into(), audio.clone()),
            ("asset-system_audio".into(), audio),
        ],
        "mixed.mp4",
    );
    assert!((rms(&mixed, 0.2, 0.5) / baseline_rms - 2.0).abs() < 0.15);
}

#[test]
fn mono_microphone_and_stereo_music_keep_equal_per_source_gain() {
    let root = Fixture::new(); let screen = root.video("screen.mp4", "black", "160x90", 1.0, false);
    let mono = root.0.join("mono.wav"); let stereo = root.0.join("stereo.wav");
    assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1"])
        .arg(&mono).status().unwrap().success());
    assert!(ffmpeg_command().args(["-v","error","-i"]).arg(&mono)
        .args(["-af","pan=stereo|c0=c0|c1=c0"]).arg(&stereo).status().unwrap().success());
    assert!(probe_media(&mono).unwrap().audio_mono); assert!(!probe_media(&stereo).unwrap().audio_mono);
    let mut project = ProjectManifest::new("channel-gain", 1.0, 10);
    project.add_recording_track(TrackKind::Screen, "screen.mp4"); project.add_recording_track(TrackKind::SystemAudio, "stereo.wav");
    let baseline = root.export(project.clone(), vec![("asset-screen".into(),screen.clone()),("asset-system_audio".into(),stereo.clone())], "baseline.mp4");
    project.add_recording_track(TrackKind::Microphone, "mono.wav");
    let mixed = root.export(project, vec![("asset-screen".into(),screen),("asset-system_audio".into(),stereo),("asset-microphone".into(),mono)], "mixed.mp4");
    assert!((rms(&mixed,0.2,0.5)/rms(&baseline,0.2,0.5)-2.0).abs() < 0.15,
        "Mono voice must not acquire a different rematrixing gain than stereo music");
}

#[test]
fn ten_minute_timeline_keeps_end_caption_and_audio_after_global_speed_change() {
    let root = Fixture::new();
    let source = root.0.join("long.mp4");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=gray:size=160x90:rate=1:duration=600",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=600",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let mut project = ProjectManifest::new("long-timeline", 600.0, 1);
    project.add_recording_track(TrackKind::Screen, "long.mp4");
    project.add_embedded_audio_track("long.mp4", None);
    project
        .apply_edit(EditOperation::AddCaption {
            start_ticks: 598_000_000,
            end_ticks: 600_000_000,
            text: "The end".into(),
        })
        .unwrap();
    project
        .apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 2000,
        })
        .unwrap();
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), source.clone()),
            ("asset-embedded_audio".into(), source),
        ],
        "long-edited.mp4",
    );
    assert!((probe_media(&output).unwrap().duration_s - 300.0).abs() < 1.1);
    assert!(
        rms(&output, 299.0, 0.7) > 0.05,
        "End-of-video sound disappeared"
    );
    let pixels = frame(&output, 299.0);
    let before_caption = frame(&output, 298.0);
    assert_eq!(pixels.len(), 160 * 90 * 3);
    assert_eq!(before_caption.len(), pixels.len());
    // At 160x90 the responsive font is only 4.5px. Antialiased white glyphs
    // need not contain a nearly pure-white pixel; measure the added text
    // against the same background before the caption instead.
    assert!(
        pixels
            .chunks_exact(3)
            .zip(before_caption.chunks_exact(3))
            .any(|(pixel, before)| pixel.iter().zip(before).all(|(value, old)| *value > old.saturating_add(32))),
        "End caption disappeared"
    );
}

#[test]
#[ignore = "explicit resource test: writes and streams a real 1.24GB raw-video MOV fixture"]
fn streams_a_gigabyte_source_with_combined_visual_features() {
    let root = Fixture::new();
    let source = root.0.join("large.mov");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=gray:size=1280x720:rate=15:duration=30",
                "-c:v",
                "rawvideo",
                "-pix_fmt",
                "rgb24"
            ])
            .arg(&source)
            .status()
            .unwrap()
            .success()
    );
    let size = std::fs::metadata(&source).unwrap().len();
    assert!(size > 1_000_000_000);
    let camera = root.video("camera.mp4", "red", "128x128", 30.0, false);
    let image = root.image("element.png", "100x60");
    let mut project = ProjectManifest::new("large-composite", 30.0, 15);
    project.add_recording_track(TrackKind::Screen, "large.mov");
    project.add_recording_track(TrackKind::Camera, "camera.mp4");
    project.set_camera_mask(VisualMask::Circle);
    element(&mut project, 200);
    project.tracks[2].clips[0].visual.rotation_milli_degrees = 45_000;
    for (property, _) in VideoAdjustmentProperty::ALL {
        project.video_adjustments.set(property, 10);
    }
    project.pointer_overlay = true;
    project.interactions.push(InteractionEvent {
        at_ticks: 0,
        kind: InteractionKind::CursorMove,
        x: 4000,
        y: 4000,
        cursor: CursorAppearance::Hand,
    });
    project.interactions.push(InteractionEvent {
        at_ticks: 1_000_000,
        kind: InteractionKind::Click,
        x: 4000,
        y: 4000,
        cursor: CursorAppearance::Hand,
    });
    project.auto_zoom = AutoZoomPlan::generate(
        AutoZoomSettings::default(),
        &project.interactions,
        project.duration_ticks,
    );
    project.output_canvas.aspect = OutputAspect::Square;
    project.output_canvas.padding_percent = 5;
    project.output_canvas.background_rgb = 0x20232f;
    project
        .apply_edit(EditOperation::AddCaption {
            start_ticks: 28_000_000,
            end_ticks: 30_000_000,
            text: "Finished".into(),
        })
        .unwrap();
    let annotations = root.0.join("annotations.json");
    let document = AnnotationDocument {
        version: 1,
        snapshots: vec![AnnotationSnapshot {
            at_ticks: 0,
            view_box: AnnotationViewBox::default(),
            strokes: vec![AnnotationStroke {
                id: 1,
                tool: AnnotationTool::Line,
                color: [255, 0, 0, 255],
                width_milli: 10,
                points: vec![
                    AnnotationPoint { x: 1000, y: 2000 },
                    AnnotationPoint { x: 9000, y: 2000 },
                ],
            }],
        }],
    };
    std::fs::write(&annotations, serde_json::to_vec(&document).unwrap()).unwrap();
    project.add_recording_track(TrackKind::Annotations, "annotations.json");
    let audio = root.0.join("tone.wav");
    assert!(
        ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=30"
            ])
            .arg(&audio)
            .status()
            .unwrap()
            .success()
    );
    project.add_recording_track(TrackKind::Microphone, "tone.wav");
    let output = root.export(
        project,
        vec![
            ("asset-screen".into(), source.clone()),
            ("asset-camera".into(), camera),
            ("asset-element".into(), image),
            ("asset-annotations".into(), annotations),
            ("asset-microphone".into(), audio),
        ],
        "large-edited.mp4",
    );
    let probe = probe_media(&output).unwrap();
    assert!((probe.duration_s - 30.0).abs() < 0.2);
    assert_eq!(std::fs::metadata(source).unwrap().len(), size);
    // Square Canvas adds 5% padding without shrinking the 1280px source.
    assert_eq!((probe.width, probe.height), (Some(1424), Some(1424)));
    assert_eq!(frame(&output, 29.0).len(), 1424 * 1424 * 3);
    assert!(rms(&output, 29.0, 0.5) > 0.05);
    println!("Successfully streamed {size} source bytes with combined effects");
}

#[test]
#[ignore = "explicit resource test: generates over 1 GB of compressed H.264 noise and exports a retimed interval"]
fn streams_a_gigabyte_compressed_source_after_retiming() {
    let root = Fixture::new();
    let source = root.0.join("large-compressed.mp4");
    let started = std::time::Instant::now();
    // Deliberately high entropy: the bytes must be actual compressed frames,
    // not sparse files, repeated padding or inflated container metadata.
    assert!(ffmpeg_command().args([
        "-v", "error", "-f", "lavfi", "-i",
        "color=gray:size=1920x1080:rate=30:duration=16",
        "-vf", "noise=alls=100:allf=t+u:all_seed=137",
        "-c:v", "libx264", "-preset", "ultrafast", "-crf", "0",
        "-pix_fmt", "yuv420p", "-threads", "2",
    ]).arg(&source).status().unwrap().success());
    let size = std::fs::metadata(&source).unwrap().len();
    assert!(size > 1_000_000_000, "compressed fixture too small: {size}");
    let original = probe_media(&source).unwrap();
    assert_eq!((original.width, original.height), (Some(1920), Some(1080)));
    let mut project = ProjectManifest::new("large-compressed", 16.0, 30);
    project.add_recording_track(TrackKind::Screen, "large-compressed.mp4");
    project.apply_edit(EditOperation::DeleteRange {
        start_ticks: 0, end_ticks: 12_000_000,
    }).unwrap();
    project.apply_edit(EditOperation::SetTrackSpeed {
        track_id: "track-screen".into(), speed_milli: 2000,
    }).unwrap();
    let output = root.export(project, vec![("asset-screen".into(), source.clone())],
        "large-compressed-retimed.mp4");
    let exported = probe_media(&output).unwrap();
    assert!((exported.duration_s - 2.0).abs() < 0.2);
    assert_eq!((exported.width, exported.height), (Some(1920), Some(1080)));
    assert_eq!(frame(&output, 1.9).len(), 1920 * 1080 * 3);
    assert_eq!(std::fs::metadata(&source).unwrap().len(), size);
    println!("Compressed fixture: {size} bytes; generate/probe/trim/2x/export/decode in {:.2}s",
        started.elapsed().as_secs_f64());
}
