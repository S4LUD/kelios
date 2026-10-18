use super::*;
use kelios_project::{ProjectManifest, TrackKind};
use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

pub struct EditorExportRequest {
    pub project: ProjectManifest,
    pub assets: Vec<(String, PathBuf)>,
    pub destination: PathBuf,
    pub quality: EditorExportQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorExportQuality {
    /// Native licensing policy selects this; it is not a frontend Pro flag.
    FreeStandard,
    Standard,
    High,
    Original,
}

impl EditorExportQuality {
    fn maximum_size(self) -> Option<(u32, u32)> {
        match self {
            Self::FreeStandard | Self::Standard => Some((1_280, 720)),
            Self::High => Some((1_920, 1_080)),
            Self::Original => None,
        }
    }

    fn crf(self) -> &'static str {
        match self {
            Self::FreeStandard | Self::Standard => "24",
            Self::High => "16",
            Self::Original => "14",
        }
    }

    fn preset(self) -> &'static str {
        match self {
            Self::FreeStandard | Self::Standard => "medium",
            Self::High | Self::Original => "slow",
        }
    }
}

pub struct EditorExportControl {
    pub cancel: Arc<AtomicBool>,
    pub progress_milli: Arc<AtomicU64>,
}

fn copyable_video_asset(project: &ProjectManifest, quality: EditorExportQuality) -> Option<&str> {
    use kelios_project::{OutputAspect, VideoAdjustments, VisualAdjustment};
    if quality != EditorExportQuality::Original
        || project.output_canvas.aspect != OutputAspect::Source
        || project.output_canvas.padding_percent != 0
        || project.output_canvas.framing.fit != kelios_project::CanvasFit::Fit
        || project.output_canvas.ambient.mode != kelios_project::CanvasBackgroundMode::Color
        || project.video_adjustments != VideoAdjustments::default()
        || !project.clip_video_adjustments.is_empty()
        || project.captions_enabled
        || project.pointer_overlay
        || project.auto_zoom.is_some()
        || !project.zoom_overrides.is_empty()
        || !project.drawing_documents.is_empty()
    {
        return None;
    }
    // Fail closed: every visual track matters, even when its current UI is hidden.
    if project.tracks.iter().any(|t| {
        !t.clips.is_empty()
            && !matches!(
                t.kind,
                TrackKind::Screen
                    | TrackKind::Audio
                    | TrackKind::Microphone
                    | TrackKind::SystemAudio
                    | TrackKind::SoundEffects
                    | TrackKind::GeneratedVoice
            )
    }) {
        return None;
    }
    let mut clips = project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Screen)
        .flat_map(|t| &t.clips);
    let clip = clips.next()?;
    if clips.next().is_some()
        || clip.timeline_start_ticks != 0
        || clip.source_start_ticks != 0
        || clip.duration_ticks != project.duration_ticks
        || clip.source_duration_ticks() != clip.duration_ticks
        || clip.speed_milli != 1000
        || clip.transition_out.is_some()
        || clip.visual != VisualAdjustment::default()
    {
        return None;
    }
    project.assets.iter().find(|a| {
        a.id == clip.asset_id
            && a.kind == kelios_project::AssetKind::Video
            && a.duration_ticks == clip.duration_ticks
    })?;
    Some(&clip.asset_id)
}

pub fn export_editor_project(
    request: EditorExportRequest,
    control: EditorExportControl,
) -> Result<()> {
    if control.cancel.load(Ordering::Acquire) {
        bail!("export canceled");
    }
    request.project.validate().map_err(anyhow::Error::msg)?;
    if !request.project.has_timeline_content() || request.project.duration_ticks==0 {
        bail!("Your timeline is empty. Add media or audio before exporting.");
    }
    let destination_identity = canonical_identity(&request.destination);
    if request
        .assets
        .iter()
        .any(|(_, path)| canonical_identity(path) == destination_identity)
    {
        bail!("export destination cannot overwrite a source asset");
    }
    let mut asset_map = request.assets.into_iter().collect::<HashMap<_, _>>();
    let first_asset = request
        .project
        .canvas_reference_asset()
        .and_then(|asset| asset_map.get(&asset.id))
        .context("original canvas reference is unavailable")?;
    let probe = probe_media(first_asset)?;
    let source_width = probe.width.context("could not determine export width")?;
    let source_height = probe.height.context("could not determine export height")?;
    let (width, height) = export_dimensions(source_width, source_height, request.quality);
    let fps = request.project.frame_rate.numerator.max(1) as f64
        / request.project.frame_rate.denominator.max(1) as f64;
    let duration = request.project.duration_seconds();
    let copy_asset = copyable_video_asset(&request.project, request.quality)
        .and_then(|id| asset_map.get(id).map(|path| (id, path)))
        .filter(|(_, path)| canonical_identity(path) == canonical_identity(first_asset))
        .filter(|_| {
            probe.video_h264
                && (source_width, source_height) == (width, height)
                && (probe.duration_s - duration).abs() <= 0.02
                && (f64::from(probe.fps) - fps).abs() < 0.001
        }).map(|(id, path)| (id.to_owned(), path.clone()));
    let copy_video = copy_asset.is_some();
    control.progress_milli.store(10, Ordering::Release);
    let generated_assets = ExportWorkspace::new()?;
    prepare_vector_element_inputs(&request.project, &mut asset_map, width, &generated_assets.path, &control.cancel)?;
    let (mut inputs, mut filter, mut video_label, audio_label) = if let Some((id, path)) = copy_asset {
        let mut inputs = vec![path.clone()];
        let mut indices = HashMap::from([(id.to_owned(), 0)]);
        let mut graph = Vec::new();
        let audio = super::editor_export_graph::append_export_audio(
            &request.project,
            &asset_map,
            &mut inputs,
            &mut indices,
            &mut graph,
        )?;
        (inputs, graph.join(";"), String::from("0:v:0"), audio)
    } else {
        build_export_graph(super::editor_export_graph::ExportGraphContext {
            project: &request.project,
            assets: &asset_map,
            size: (width, height),
            source_size: (source_width, source_height),
            fps,
            generated_assets: &generated_assets.path,
            cancel: &control.cancel,
            progress_milli: &control.progress_milli,
        })?
    };
    if request.quality == EditorExportQuality::FreeStandard {
        let canvas = request.project.output_canvas.dimensions(width, height);
        let capped = free_output_dimensions(canvas.0, canvas.1);
        if capped != canvas {
            filter.push_str(&format!(";{video_label}scale={}:{}:flags=lanczos,setsar=1[free_output]", capped.0, capped.1));
            video_label = "[free_output]".into();
        }
        // Native policy alone selects FreeStandard. Branding is applied last,
        // outside editable tracks, so neither captions nor canvas edits hide it.
        let (size, inset) = kelios_project::export_watermark_layout(f64::from(capped.0), f64::from(capped.1));
        let artwork = generated_assets.path.join("kelios-export-watermark.png");
        super::render_svg_asset_at_width(kelios_project::EXPORT_WATERMARK_SVG.as_bytes(), &artwork, size.round().max(1.0) as u32)?;
        let input = inputs.len();
        inputs.push(artwork);
        filter.push_str(&format!(";[{input}:v:0]format=rgba[export_mark];{video_label}[export_mark]overlay=x=main_w-overlay_w-{inset:.3}:y=main_h-overlay_h-{inset:.3}:eof_action=repeat:repeatlast=1:shortest=0:format=auto,format=yuv420p[branded_output]"));
        video_label = "[branded_output]".into();
    }
    if control.cancel.load(Ordering::Acquire) {
        bail!("export canceled");
    }
    control.progress_milli.fetch_max(100, Ordering::AcqRel);
    let parent = request
        .destination
        .parent()
        .context("export destination has no parent")?;
    std::fs::create_dir_all(parent)?;
    let temporary = request
        .destination
        .with_extension(format!("{}.partial.mp4", std::process::id()));
    let _ = std::fs::remove_file(&temporary);

    let mut command = ffmpeg_command();
    // The generated ASS file is referenced by basename in the filter script;
    // changing only FFmpeg's working directory avoids Windows drive-colon
    // escaping problems in filter option strings.
    command.current_dir(&generated_assets.path);
    command.args(["-hide_banner", "-v", "error", "-nostdin", "-y"]);
    for input in inputs {
        if input.extension().and_then(|value| value.to_str()) == Some("ffconcat") {
            command.args(["-f", "concat", "-safe", "0"]);
        }
        command.arg("-i").arg(input);
    }
    // Auto-Zoom plans can contain many focus points. A script avoids the
    // Windows command-line length limit while keeping the graph deterministic.
    let filter_script = generated_assets.path.join("editor-filter.ffscript");
    if !filter.is_empty() {
        std::fs::write(&filter_script, filter.as_bytes())?;
        command.arg("-filter_complex_script").arg(&filter_script);
    }
    command.args(["-map", &video_label]);
    if let Some(audio) = audio_label.as_deref() {
        command.args(["-map", audio, "-c:a", "aac", "-b:a", "192k"]);
    } else {
        command.arg("-an");
    }
    if copy_video {
        // Never attach filters, CRF, pixel conversion or an output frame-rate
        // override to copied video. Preserve the original encoded packets.
        command.args(["-c:v", "copy"]);
    } else {
        command.args([
            "-c:v",
            "libx264",
            "-preset",
            request.quality.preset(),
            "-crf",
            request.quality.crf(),
            // Allocate more detail to low-contrast screen regions and reduce
            // smoothing of text edges. This is still compatible, lossy 4:2:0.
            "-x264-params",
            "aq-mode=3:deblock=-1,-1",
            "-pix_fmt",
            "yuv420p",
            "-r",
            &format!("{fps:.6}"),
        ]);
    }
    command.args([
        "-t",
        &format!("{duration:.6}"),
        "-movflags",
        "+faststart",
        "-map_metadata",
        "-1",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    command
        .arg(&temporary)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().context("failed to start editor export")?;
    let stdout = child
        .stdout
        .take()
        .context("export progress pipe is unavailable")?;
    let stderr = drain_stderr(child.stderr.take());
    let progress = control.progress_milli.clone();
    let progress_reader = thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(|line| line.ok())
        {
            if let Some(value) = line.strip_prefix("out_time_us=")
                && let Ok(micros) = value.parse::<u64>()
            {
                let total = (duration * 1_000_000.0).round().max(1.0) as u64;
                progress.store(100 + micros.saturating_mul(900) / total, Ordering::Release);
            }
        }
    });
    let status = loop {
        if control.cancel.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = progress_reader.join();
            let _ = std::fs::remove_file(&temporary);
            bail!("export canceled");
        }
        if let Some(status) = child.try_wait()? {
            break status;
        }
        std::thread::sleep(Duration::from_millis(80));
    };
    let _ = progress_reader.join();
    if !status.success() {
        let _ = std::fs::remove_file(&temporary);
        bail!("FFmpeg export failed: {}", stderr_text(&stderr));
    }
    if let Err(error) = validate_output(&temporary) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error).context("export output validation failed");
    }
    // A successful mux/header alone must not publish a truncated or wrongly
    // sized export. Allow normal frame/container rounding, not missing content.
    let output_check = probe_media(&temporary).and_then(|output| {
        let canvas = request.project.output_canvas.dimensions(width, height);
        let expected_size = if request.quality == EditorExportQuality::FreeStandard { free_output_dimensions(canvas.0,canvas.1) } else { canvas };
        if (output.duration_s - duration).abs() > (2.0 / fps).max(0.05)
            || (output.width, output.height) != (Some(expected_size.0), Some(expected_size.1))
            || (audio_label.is_some() && !output.has_audio)
        {
            bail!("export duration, dimensions or audio did not match the project");
        }
        Ok(())
    });
    if let Err(error) = output_check {
        let _ = std::fs::remove_file(&temporary);
        return Err(error).context("export media validation failed");
    }
    if control.cancel.load(Ordering::Acquire) {
        let _ = std::fs::remove_file(&temporary);
        bail!("export canceled");
    }
    if let Err(error) = publish_export(&temporary, &request.destination) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error);
    }
    control.progress_milli.store(1_000, Ordering::Release);
    Ok(())
}

fn prepare_vector_element_inputs(project: &ProjectManifest, assets: &mut HashMap<String, PathBuf>, output_width: u32, workspace: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut widths = HashMap::<String, u32>::new();
    for clip in project.tracks.iter().filter(|track| matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted).flat_map(|track| &track.clips) {
        let Some(path) = assets.get(&clip.asset_id) else { continue; };
        if path.extension().and_then(|extension| extension.to_str()).is_none_or(|extension| !extension.eq_ignore_ascii_case("svg")) { continue; }
        let width = (f64::from(output_width) * f64::from(clip.visual.scale_milli) / 1000.0).ceil().max(2.0) as u32;
        widths.entry(clip.asset_id.clone()).and_modify(|old| *old = (*old).max(width)).or_insert(width);
    }
    for (index, (id, width)) in widths.into_iter().enumerate() {
        if cancel.load(Ordering::Acquire) { bail!("export canceled"); }
        let svg = std::fs::read(&assets[&id]).context("could not read vector element")?;
        let raster = workspace.join(format!("vector-element-{index}.png"));
        super::render_svg_asset_at_width(&svg, &raster, width)?;
        assets.insert(id, raster);
    }
    Ok(())
}

fn export_dimensions(width: u32, height: u32, quality: EditorExportQuality) -> (u32, u32) {
    if quality == EditorExportQuality::FreeStandard { return free_output_dimensions(width,height); }
    let width = width.max(2);
    let height = height.max(2);
    let Some((maximum_width, maximum_height)) = quality.maximum_size() else {
        return ((width & !1).max(2), (height & !1).max(2));
    };
    let scale = (maximum_width as f64 / width as f64)
        .min(maximum_height as f64 / height as f64)
        .min(1.0);
    let scaled_width = ((width as f64 * scale).floor() as u32 & !1).max(2);
    let scaled_height = ((height as f64 * scale).floor() as u32 & !1).max(2);
    (scaled_width, scaled_height)
}

fn free_output_dimensions(width: u32, height: u32) -> (u32,u32) {
    let width = width.max(2); let height = height.max(2);
    let scale = (1280.0 / f64::from(width.max(height))).min(720.0 / f64::from(width.min(height))).min(1.0);
    (((f64::from(width)*scale).floor() as u32 & !1).max(2), ((f64::from(height)*scale).floor() as u32 & !1).max(2))
}

#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod tests {
    use super::*;

    #[test]
    fn background_only_export_keeps_canvas_elements_captions_and_audio() {
        use kelios_project::{AssetKind,EditOperation,OutputAspect,ProjectAsset};
        let directory=tempfile::tempdir().unwrap();
        let video=directory.path().join("screen.mp4");
        let audio=directory.path().join("voice.wav");
        let vector=directory.path().join("element.svg");
        let output=directory.path().join("background.mp4");
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=c=green:s=320x180:r=12:d=3","-c:v","libx264","-pix_fmt","yuv420p"]).arg(&video).status().unwrap().success());
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","sine=frequency=440:duration=1.5","-c:a","pcm_s16le"]).arg(&audio).status().unwrap().success());
        std::fs::write(&vector,br##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100" fill="#ff0000"/></svg>"##).unwrap();
        let mut project=ProjectManifest::new("background-export",3.0,12);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.assets.push(ProjectAsset {id:"voice".into(),kind:AssetKind::Audio,display_name:Some("Voiceover".into()),is_element:false,generated:true,relative_path:"voice.wav".into(),duration_ticks:1_500_000,waveform:None});
        project.assets.push(ProjectAsset {id:"element".into(),kind:AssetKind::Image,display_name:None,is_element:true,generated:true,relative_path:"element.svg".into(),duration_ticks:1_000_000,waveform:None});
        project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"voice".into(),timeline_start_ticks:250_000,as_element:false}).unwrap();
        project.apply_edit(EditOperation::AddAssetToTimeline {asset_id:"element".into(),timeline_start_ticks:500_000,as_element:true}).unwrap();
        project.apply_edit(EditOperation::AddCaption {start_ticks:250_000,end_ticks:1_600_000,text:"Hello world".into()}).unwrap();
        project.captions_enabled=true;
        project.output_canvas.background_rgb=0x2040c0;
        project.output_canvas.aspect=OutputAspect::Square;
        project.output_canvas.padding_percent=10;
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert_eq!(project.duration_ticks,1_750_000);
        let expected_size=project.output_canvas.dimensions(320,180);
        let originals=[std::fs::read(&video).unwrap(),std::fs::read(&audio).unwrap(),std::fs::read(&vector).unwrap()];
        export_editor_project(EditorExportRequest {
            project,assets:vec![("asset-screen".into(),video.clone()),("voice".into(),audio.clone()),("element".into(),vector.clone())],
            destination:output.clone(),quality:EditorExportQuality::Original,
        },EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();
        assert_eq!((probe.width,probe.height),(Some(expected_size.0),Some(expected_size.1)));
        assert!((f64::from(probe.fps)-12.0).abs()<0.01);
        assert!((probe.duration_s-1.75).abs()<0.1);
        assert!(probe.has_audio);
        let frame=ffmpeg_command().args(["-v","error","-ss","0.8","-i"]).arg(&output)
            .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(frame.status.success(),"{}",String::from_utf8_lossy(&frame.stderr));
        let (w,h)=(expected_size.0 as usize,expected_size.1 as usize);
        assert_eq!(frame.stdout.len(),w*h*3);
        let pixel=|x:usize,y:usize|&frame.stdout[(y*w+x)*3..(y*w+x)*3+3];
        assert!(pixel(2,2)[2]>150 && pixel(2,2)[0]<60,"Canvas padding must be blue");
        assert!(pixel(w/2,h/2)[0]>180 && pixel(w/2,h/2)[2]<60,"The element must render without a main video");
        assert!(frame.stdout.chunks_exact(3).any(|p|p.iter().all(|channel|*channel>220)),"Captions must render on the background");
        let samples=ffmpeg_command().args(["-v","error","-ss","0.6","-i"]).arg(&output)
            .args(["-t","0.3","-vn","-ac","1","-ar","8000","-f","s16le","pipe:1"]).output().unwrap();
        assert!(samples.status.success());
        assert!(samples.stdout.chunks_exact(2).any(|b|i16::from_le_bytes([b[0],b[1]]).unsigned_abs()>500),"Voiceover must remain audible");
        assert_eq!([std::fs::read(video).unwrap(),std::fs::read(audio).unwrap(),std::fs::read(vector).unwrap()],originals);
    }

    #[test]
    fn empty_background_timeline_cannot_export_or_publish_a_file() {
        let directory=tempfile::tempdir().unwrap();
        let mut project=ProjectManifest::new("empty-export",1.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.apply_edit(kelios_project::EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        let destination=directory.path().join("empty.mp4");
        let error=export_editor_project(EditorExportRequest {project,assets:vec![],destination:destination.clone(),quality:EditorExportQuality::Standard},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap_err();
        assert!(error.to_string().contains("Your timeline is empty"));
        assert!(!destination.exists());
    }

    #[test]
    fn caption_only_background_exports_with_no_timeline_media_inputs() {
        use kelios_project::EditOperation;
        let directory=tempfile::tempdir().unwrap();
        let video=directory.path().join("screen.mp4");
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=c=red:s=180x320:r=24:d=1","-c:v","libx264","-pix_fmt","yuv420p"]).arg(&video).status().unwrap().success());
        let mut project=ProjectManifest::new("caption-only",1.0,24);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.apply_edit(EditOperation::AddCaption {start_ticks:0,end_ticks:1_000_000,text:"Only captions remain".into()}).unwrap();
        project.captions_enabled=true;
        project.output_canvas.background_rgb=0x2040c0;
        project.apply_edit(EditOperation::DeleteClip {clip_id:"clip-screen".into()}).unwrap();
        assert_eq!(project.duration_ticks,1_000_000);
        let output=directory.path().join("captions.mp4");
        export_editor_project(EditorExportRequest {project,assets:vec![("asset-screen".into(),video)],destination:output.clone(),quality:EditorExportQuality::FreeStandard},
            EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();
        assert_eq!((probe.width,probe.height),(Some(180),Some(320)));
        assert!((f64::from(probe.fps)-24.0).abs()<0.01);
        assert!(!probe.has_audio);
        let frame=ffmpeg_command().args(["-v","error","-ss","0.5","-i"]).arg(output)
            .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(frame.status.success());
        assert_eq!(frame.stdout.len(),180*320*3);
        assert!(frame.stdout[2]>150 && frame.stdout[0]<60,"The full frame, not just padding, must use the canvas background");
        assert!(frame.stdout.chunks_exact(3).any(|p|p.iter().all(|channel|*channel>220)),"Caption text must be present");
    }

    #[test]
    fn full_length_imported_audio_exports_beyond_video_with_black_tail() {
        let directory=tempfile::tempdir().unwrap();
        let video=directory.path().join("screen.mp4");
        let audio=directory.path().join("music.wav");
        let output=directory.path().join("export.mp4");
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=c=red:s=160x90:r=10:d=1","-c:v","libx264","-pix_fmt","yuv420p"]).arg(&video).status().unwrap().success());
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","sine=frequency=440:duration=2","-c:a","pcm_s16le"]).arg(&audio).status().unwrap().success());
        let mut project=ProjectManifest::new("audio-tail",1.0,10);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.assets.push(kelios_project::ProjectAsset {id:"music".into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:"music.wav".into(),duration_ticks:2_000_000,waveform:None});
        project.apply_edit(kelios_project::EditOperation::AddAssetToTimeline {asset_id:"music".into(),timeline_start_ticks:0,as_element:false}).unwrap();
        assert_eq!(project.duration_ticks,2_000_000);
        export_editor_project(EditorExportRequest {
            project, assets:vec![("asset-screen".into(),video),("music".into(),audio)],
            destination:output.clone(),quality:EditorExportQuality::Original,
        },EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();
        assert!((probe.duration_s-2.0).abs()<0.15);
        let frame=ffmpeg_command().args(["-v","error","-ss","1.5","-i"]).arg(&output)
            .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","pipe:1"]).output().unwrap();
        assert!(frame.status.success());
        assert_eq!(frame.stdout.len(),160*90*3);
        assert!(frame.stdout.iter().all(|pixel|*pixel<12),"video tail must be black");
        let tail=ffmpeg_command().args(["-v","error","-ss","1.3","-i"]).arg(&output)
            .args(["-t","0.4","-vn","-ac","1","-ar","8000","-f","s16le","pipe:1"]).output().unwrap();
        assert!(tail.status.success());
        let samples=tail.stdout.chunks_exact(2).map(|b|i16::from_le_bytes([b[0],b[1]])).collect::<Vec<_>>();
        assert!(samples.len()>2000);
        assert!(samples.iter().map(|sample|f64::from(*sample).abs()).sum::<f64>()/samples.len() as f64>100.0,"audio must remain audible after the video ends");
    }

    #[test]
    fn vector_elements_export_at_scaled_output_resolution() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("screen.mp4");
        let vector = directory.path().join("element.svg");
        let output = directory.path().join("export.mp4");
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=c=black:s=400x224:r=10:d=1","-c:v","libx264","-pix_fmt","yuv420p"]).arg(&source).status().unwrap().success());
        std::fs::write(&vector, br##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="100"><rect width="400" height="100" fill="#ff0000"/></svg>"##).unwrap();
        let mut project = ProjectManifest::new("vector-export", 1.0, 10);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.assets.push(kelios_project::ProjectAsset {
            id:"vector".into(),kind:kelios_project::AssetKind::Image,display_name:Some("Vector".into()),
            is_element:true,generated:true,relative_path:"element.svg".into(),duration_ticks:1_000_000,waveform:None,
        });
        project.apply_edit(kelios_project::EditOperation::AddAssetToTimeline {asset_id:"vector".into(),timeline_start_ticks:0,as_element:true}).unwrap();
        project.tracks.iter_mut().find(|track|track.kind==TrackKind::Stickers).unwrap().clips[0].visual.scale_milli=3000;
        let mut prepared = HashMap::from([("vector".to_owned(), vector.clone())]);
        prepare_vector_element_inputs(&project, &mut prepared, 400, directory.path(), &AtomicBool::new(false)).unwrap();
        assert_eq!(resvg::tiny_skia::Pixmap::load_png(&prepared["vector"]).unwrap().width(),1200);
        assert!(vector.is_file(), "Preparation must not rewrite the source vector");
        export_editor_project(EditorExportRequest {
            project, assets:vec![("asset-screen".into(),source),("vector".into(),vector)],
            destination:output.clone(),quality:EditorExportQuality::Original,
        },EditorExportControl {cancel:Arc::new(AtomicBool::new(false)),progress_milli:Arc::new(AtomicU64::new(0))}).unwrap();
        let probe=probe_media(&output).unwrap();
        assert_eq!((probe.width,probe.height),(Some(400),Some(224)));
        let frame=ffmpeg_command().args(["-v","error","-ss","0.5","-i"]).arg(&output)
            .args(["-frames:v","1","-f","rawvideo","-pix_fmt","rgb24","-"]).output().unwrap();
        assert!(frame.status.success());
        let center=(112*400+200)*3;
        assert!(frame.stdout[center]>180 && frame.stdout[center+1]<60,"Export must contain the vector overlay");
    }
    use std::sync::atomic::AtomicBool;

    #[test]
    fn rendered_quality_preserves_screen_detail_without_changing_resolution_limits() {
        assert_eq!(EditorExportQuality::Standard.crf(), "24");
        assert_eq!(EditorExportQuality::High.crf(), "16");
        assert_eq!(EditorExportQuality::Original.crf(), "14");
        assert_eq!(EditorExportQuality::High.preset(), "slow");
        assert_eq!(EditorExportQuality::Original.preset(), "slow");
        assert_eq!(EditorExportQuality::Standard.preset(), "medium");
        assert_eq!(
            export_dimensions(1920, 1080, EditorExportQuality::Original),
            (1920, 1080)
        );
    }

    #[test]
    fn lossless_copy_requires_a_full_neutral_video_and_source_quality() {
        let mut project = ProjectManifest::new("copy", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::SystemAudio, "audio.wav");
        assert_eq!(
            copyable_video_asset(&project, EditorExportQuality::Original),
            Some("asset-screen")
        );
        assert!(copyable_video_asset(&project, EditorExportQuality::High).is_none());
        assert!(copyable_video_asset(&project, EditorExportQuality::Standard).is_none());
        // Audio gain does not require re-encoding the video stream.
        project.tracks[1].clips[0].audio.gain_milli = 500;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_some());
        let neutral = project.clone();
        for kind in [
            TrackKind::Camera,
            TrackKind::Media,
            TrackKind::Stickers,
            TrackKind::Annotations,
            TrackKind::Captions,
        ] {
            let mut modified = neutral.clone();
            modified.add_recording_track(kind, "overlay");
            assert!(copyable_video_asset(&modified, EditorExportQuality::Original).is_none());
        }
        project.pointer_overlay = true;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.captions_enabled = true;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.output_canvas.padding_percent = 5;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.video_adjustments.brightness = 5;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.tracks[0].clips[0].speed_milli = 3000;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.tracks[0].clips[0].source_start_ticks = 1;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral.clone();
        project.duration_ticks -= 10_000;
        project.tracks[0].clips[0].duration_ticks = project.duration_ticks;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
        project = neutral;
        project.tracks[0].clips[0].visual.opacity_milli = 500;
        assert!(copyable_video_asset(&project, EditorExportQuality::Original).is_none());
    }

    #[test]
    fn source_export_preserves_encoded_video_with_audio_sidecar() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-copy-export-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("screen.mp4");
        let audio = root.join("audio.wav");
        let destination = root.join("export.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            generated.status.success(),
            "{}",
            String::from_utf8_lossy(&generated.stderr)
        );
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=1"
                ])
                .arg(&audio)
                .output()
                .unwrap()
                .status
                .success()
        );
        let mut project = ProjectManifest::new("lossless", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::SystemAudio, "audio.wav");
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    ("asset-screen".into(), source.clone()),
                    ("asset-system_audio".into(), audio),
                ],
                destination: destination.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let packet_hash = |path: &Path| {
            let result = ffmpeg_command()
                .args(["-v", "error", "-i"])
                .arg(path)
                .args([
                    "-map", "0:v:0", "-c:v", "copy", "-f", "hash", "-hash", "sha256", "-",
                ])
                .output()
                .unwrap();
            assert!(result.status.success());
            result.stdout
        };
        assert_eq!(
            packet_hash(&source),
            packet_hash(&destination),
            "encoded video payload must be unchanged"
        );
        let output = probe_media(&destination).unwrap();
        assert!(output.has_audio);
        assert!((output.duration_s - 1.0).abs() < 0.05);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn exports_a_trimmed_project_with_audio() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-export-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=navy:s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(generated.success());
        let mut project = ProjectManifest::new("export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_embedded_audio_track("source.mp4", None);
        project.pointer_overlay = true;
        // A real recording can contain hundreds of pointer samples in only a
        // few seconds. Keep this dense enough to catch FFmpeg expression-depth
        // regressions in the cursor overlay graph.
        project
            .interactions
            .extend((0_u64..187).map(|index| kelios_project::InteractionEvent {
                at_ticks: 100_000 + index * 4_000,
                kind: kelios_project::InteractionKind::CursorMove,
                x: 2_000 + ((index * 31) % 6_000) as u16,
                y: 2_000 + ((index * 17) % 6_000) as u16,
                cursor: kelios_project::CursorAppearance::Arrow,
            }));
        project.interactions.push(kelios_project::InteractionEvent {
            at_ticks: 250_000,
            kind: kelios_project::InteractionKind::Click,
            x: 7_500,
            y: 2_500,
            cursor: kelios_project::CursorAppearance::Arrow,
        });
        project
            .interactions
            .sort_by_key(|interaction| interaction.at_ticks);
        project.auto_zoom = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source.clone()),
                    (String::from("asset-embedded_audio"), source),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!((probe.duration_s - 1.0).abs() < 0.1);
        assert_eq!((probe.width, probe.height), (Some(320), Some(180)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_visible_transcript_captions() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-caption-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("captions", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.transcripts.push(kelios_project::TranscriptTrack {
            id: String::from("captions"),
            language: String::from("en"),
            source_track_id: None,
            segments: vec![kelios_project::TranscriptSegment {
                id: String::from("segment"),
                start_ticks: 100_000,
                end_ticks: 900_000,
                linked_media: false,
                words: vec![kelios_project::TranscriptWord {
                    id: String::from("word"),
                    text: String::from("HELLO"),
                    start_ticks: 100_000,
                    end_ticks: 900_000,
                }],
            }],
        });
        project.captions_enabled = true;
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![(String::from("asset-screen"), source)],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let frame = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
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
        assert!(frame.status.success());
        assert!(frame.stdout.iter().any(|channel| *channel > 200));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_square_canvas_with_background_and_padding() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-canvas-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=navy:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("square-canvas", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.output_canvas = kelios_project::OutputCanvas {
            aspect: kelios_project::OutputAspect::Square,
            background_rgb: 0xFF0000,
            padding_percent: 10,
            ..kelios_project::OutputCanvas::default()
        };
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![(String::from("asset-screen"), source)],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert_eq!((probe.width, probe.height), (Some(400), Some(400)));
        let frame = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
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
        assert!(frame.status.success());
        assert!(frame.stdout.len() >= 400 * 400 * 3);
        let corner = &frame.stdout[..3];
        let center = &frame.stdout[(200 * 400 + 200) * 3..(200 * 400 + 200) * 3 + 3];
        assert!(corner[0] > 200 && corner[1] < 60 && corner[2] < 60);
        assert!(center[0] < 80 && center[2] > center[0]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_sped_video_track_with_synced_audio() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-speed-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=30:d=4",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:duration=4",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-shortest",
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("speed-export", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_embedded_audio_track("source.mp4", None);
        project
            .apply_edit(kelios_project::EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 2_000_000,
            })
            .unwrap();
        let track_id = project
            .tracks
            .iter()
            .find(|track| track.kind == kelios_project::TrackKind::Screen)
            .unwrap()
            .id
            .clone();
        for speed_milli in [250u16, 500, 1_000, 2_000, 3_000] {
            let mut edited = project.clone();
            edited
                .apply_edit(kelios_project::EditOperation::SetTrackSpeed {
                    track_id: track_id.clone(),
                    speed_milli,
                })
                .unwrap();
            let output = root.join(format!("output-{speed_milli}.mp4"));
            export_editor_project(
                EditorExportRequest {
                    project: edited,
                    assets: vec![
                        (String::from("asset-screen"), source.clone()),
                        (String::from("asset-embedded_audio"), source.clone()),
                    ],
                    destination: output.clone(),
                    quality: EditorExportQuality::Original,
                },
                EditorExportControl {
                    cancel: Arc::new(AtomicBool::new(false)),
                    progress_milli: Arc::new(AtomicU64::new(0)),
                },
            )
            .unwrap();
            let probe = probe_media(&output).unwrap();
            let expected = 4.0 / (f64::from(speed_milli) / 1_000.0);
            assert!(
                (probe.duration_s - expected).abs() < 0.1,
                "speed {speed_milli}"
            );
            assert!(probe.has_audio);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_imported_video_and_faded_audio_tracks() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-import-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let screen = root.join("screen.mp4");
        let imported = root.join("imported.mp4");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p"
                ])
                .arg(&screen)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=160x90:r=30:d=1",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=880:duration=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "aac",
                    "-shortest"
                ])
                .arg(&imported)
                .status()
                .unwrap()
                .success()
        );

        let mut project = ProjectManifest::new("import-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-import-video"),
            kind: kelios_project::AssetKind::Video,
            display_name: Some(String::from("imported.mp4")),
            is_element: false,
            generated: false,
            relative_path: String::from("imported.mp4"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-import-audio"),
            kind: kelios_project::AssetKind::Audio,
            display_name: Some(String::from("imported.mp4")),
            is_element: false,
            generated: false,
            relative_path: String::from("imported.mp4"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-import-video"),
                timeline_start_ticks: 0,
                as_element: false,
            })
            .unwrap();
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-import-audio"),
                timeline_start_ticks: 0,
                as_element: false,
            })
            .unwrap();
        let audio_clip = project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Audio)
            .unwrap()
            .clips[0]
            .id
            .clone();
        project
            .apply_edit(kelios_project::EditOperation::SetAudioFades {
                clip_id: audio_clip,
                fade_in_ticks: 200_000,
                fade_out_ticks: 200_000,
            })
            .unwrap();
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-import-video"), imported.clone()),
                    (String::from("asset-import-audio"), imported),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!(probe.has_audio);
        assert!((probe.duration_s - 1.0).abs() < 0.1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_animated_elements() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-elements-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let screen = root.join("screen.mp4");
        let element = root.join("element.png");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=s=320x180:r=30:d=2",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&screen)
                .status()
                .unwrap()
                .success()
        );
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=yellow:s=80x80:d=0.1",
                    "-frames:v",
                    "1",
                ])
                .arg(&element)
                .status()
                .unwrap()
                .success()
        );
        let mut project = ProjectManifest::new("elements-export-test", 2.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(kelios_project::EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 1_000_000,
            })
            .unwrap();
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-element"),
            kind: kelios_project::AssetKind::Image,
            display_name: Some(String::from("Star")),
            is_element: true,
            generated: true,
            relative_path: String::from("element.png"),
            duration_ticks: 1_000_000,
            waveform: None,
        });
        project
            .apply_edit(kelios_project::EditOperation::AddAssetToTimeline {
                asset_id: String::from("asset-element"),
                timeline_start_ticks: 500_000,
                as_element: true,
            })
            .unwrap();
        let element_clip = project
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Stickers)
            .unwrap()
            .clips[0]
            .id
            .clone();
        project
            .apply_edit(kelios_project::EditOperation::SetElementVisual {
                clip_id: element_clip,
                position_x_milli: 200,
                position_y_milli: -100,
                scale_milli: 500,
                opacity_milli: 900,
                rotation_milli_degrees: 15_000,
                entrance_animation: kelios_project::ElementAnimation::Scale,
                exit_animation: kelios_project::ElementAnimation::Fade,
                animation_duration_ticks: 200_000,
            })
            .unwrap();
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-element"), element),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let probe = probe_media(&output).unwrap();
        assert!((probe.duration_s - 2.0).abs() < 0.1);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exported_camera_movements_and_all_three_shapes_match_recorded_layouts() {
        let workspace = ExportWorkspace::new().unwrap();
        let screen = workspace.path.join("screen.mp4");
        let camera = workspace.path.join("camera.mp4");
        let output = workspace.path.join("output.mp4");
        for (color, path) in [("black", &screen), ("red", &camera)] {
            assert!(
                ffmpeg_command()
                    .args(["-v", "error", "-f", "lavfi", "-i"])
                    .arg(format!("color=c={color}:s=320x180:r=30:d=1"))
                    .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
                    .arg(path)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let mut project = ProjectManifest::new("camera-movement-export", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        let clips = &mut project.tracks[1].clips;
        clips[0].duration_ticks = 333_333;
        clips[0].visual.mask = kelios_project::VisualMask::Circle;
        clips[0].visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 100,
            y_milli: 100,
            width_milli: 200,
            height_milli: 356,
        });
        let mut moved = clips[0].clone();
        moved.id = String::from("camera-moved");
        moved.timeline_start_ticks = 333_333;
        moved.source_start_ticks = 333_333;
        moved.visual.mask = kelios_project::VisualMask::None;
        moved.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 625,
            y_milli: 100,
            width_milli: 300,
            height_milli: 300,
        });
        let mut portrait = moved.clone();
        portrait.id = String::from("camera-portrait");
        portrait.timeline_start_ticks = 666_666;
        portrait.source_start_ticks = 666_666;
        portrait.duration_ticks = 333_334;
        portrait.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 400,
            y_milli: 300,
            width_milli: 169,
            height_milli: 533,
        });
        clips.push(moved);
        clips.push(portrait);
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), screen),
                    (String::from("asset-camera"), camera),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        // Circle corner is transparent; landscape/portrait corners are solid.
        // Portrait extends downwards, not into the old landscape footprint.
        for (time, red_x, red_y, black_x, black_y) in [
            ("0.2", 64, 50, 34, 20),
            ("0.5", 202, 20, 64, 50),
            ("0.8", 130, 140, 245, 30),
        ] {
            let frame = ffmpeg_command()
                .args(["-v", "error", "-ss", time, "-i"])
                .arg(&output)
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
            assert!(frame.status.success());
            assert_eq!(frame.stdout.len(), 320 * 180 * 3);
            let red = (red_y * 320 + red_x) * 3;
            let black = (black_y * 320 + black_x) * 3;
            assert!(
                frame.stdout[red] > 180 && frame.stdout[red + 1] < 60,
                "camera missing at {time}"
            );
            assert!(
                frame.stdout[black] < 40,
                "old camera position persisted at {time}"
            );
        }
    }

    #[test]
    fn exports_a_composited_circle_camera() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-camera-export-test-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let output = root.join("output.mp4");
        let generated = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(generated.success());
        let mut project = ProjectManifest::new("camera-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_recording_track(TrackKind::Camera, "source.mp4");
        let camera = project
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
            .unwrap();
        camera.clips[0].visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 700,
            y_milli: 650,
            width_milli: 250,
            height_milli: 300,
        });
        camera.clips[0].visual.mask = kelios_project::VisualMask::Circle;
        camera.clips[0].duration_ticks = 500_000;
        let mut rectangle = camera.clips[0].clone();
        rectangle.id = String::from("clip-camera-layout-1");
        rectangle.timeline_start_ticks = 500_000;
        rectangle.source_start_ticks = 500_000;
        rectangle.visual.mask = kelios_project::VisualMask::None;
        rectangle.visual.composition = Some(kelios_project::CompositionRect {
            x_milli: 650,
            y_milli: 700,
            width_milli: 300,
            height_milli: 250,
        });
        camera.clips.push(rectangle);
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source.clone()),
                    (String::from("asset-camera"), source),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        assert!(output.metadata().unwrap().len() > 1_024);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exports_annotation_snapshots_into_the_video() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("kelios-annotation-export-{unique}"));
        std::fs::create_dir_all(&root).unwrap();
        let source = root.join("source.mp4");
        let annotations = root.join("annotations.json");
        let output = root.join("output.mp4");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=black:s=320x180:r=30:d=1",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let document = kelios_project::AnnotationDocument {
            version: 1,
            snapshots: vec![kelios_project::AnnotationSnapshot {
                at_ticks: 0,
                view_box: kelios_project::AnnotationViewBox::default(),
                strokes: vec![kelios_project::AnnotationStroke {
                    id: 1,
                    tool: kelios_project::AnnotationTool::Line,
                    color: [255, 0, 0, 255],
                    width_milli: 30,
                    points: vec![
                        kelios_project::AnnotationPoint { x: 1_000, y: 5_000 },
                        kelios_project::AnnotationPoint { x: 9_000, y: 5_000 },
                    ],
                }],
            }],
        };
        std::fs::write(&annotations, serde_json::to_vec(&document).unwrap()).unwrap();
        let mut project = ProjectManifest::new("annotation-export-test", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project.add_recording_track(TrackKind::Annotations, "annotations.json");
        export_editor_project(
            EditorExportRequest {
                project,
                assets: vec![
                    (String::from("asset-screen"), source),
                    (String::from("asset-annotations"), annotations),
                ],
                destination: output.clone(),
                quality: EditorExportQuality::Original,
            },
            EditorExportControl {
                cancel: Arc::new(AtomicBool::new(false)),
                progress_milli: Arc::new(AtomicU64::new(0)),
            },
        )
        .unwrap();
        let pixel = ffmpeg_command()
            .args(["-v", "error", "-ss", "0.5", "-i"])
            .arg(&output)
            .args([
                "-vf",
                "crop=2:2:160:90",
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
        assert!(pixel.status.success());
        assert!(pixel.stdout.len() >= 3);
        assert!(pixel.stdout[0] > 150 && pixel.stdout[0] > pixel.stdout[1] * 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn free_export_caps_the_final_canvas_not_only_the_source_video() {
        let root = std::env::temp_dir().join(format!("kelios-free-export-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&root).unwrap();
        let source = root.join("screen.mp4");
        let generated = ffmpeg_command().args(["-v","error","-f","lavfi","-i","color=c=blue:s=1280x720:r=30","-t","0.2","-c:v","libx264","-pix_fmt","yuv420p","-y"]).arg(&source).status().unwrap();
        assert!(generated.success());
        for aspect in [kelios_project::OutputAspect::Source, kelios_project::OutputAspect::Square, kelios_project::OutputAspect::Portrait] {
            let mut project = ProjectManifest::new("free-canvas",0.2,30);
            project.add_recording_track(TrackKind::Screen,"screen.mp4");
            project.output_canvas.aspect = aspect;
            project.output_canvas.padding_percent = 10;
            let original = project.clone();
            let output = root.join(format!("{aspect:?}.mp4"));
            export_editor_project(EditorExportRequest { project, assets:vec![("asset-screen".into(),source.clone())], destination:output.clone(), quality:EditorExportQuality::FreeStandard },
                EditorExportControl { cancel:Arc::new(AtomicBool::new(false)), progress_milli:Arc::new(AtomicU64::new(0)) }).unwrap();
            let probe = probe_media(&output).unwrap();
            let (width,height) = (probe.width.unwrap(),probe.height.unwrap());
            assert!(width.max(height)<=1280 && width.min(height)<=720);
            assert!(original.output_canvas.padding_percent==10);
            std::fs::remove_file(output).unwrap();
        }
        std::fs::remove_file(source).unwrap(); std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn free_output_cap_handles_portrait_square_padding_and_small_sources() {
        assert_eq!(free_output_dimensions(3840,2160),(1280,720));
        assert_eq!(free_output_dimensions(2160,3840),(720,1280));
        assert_eq!(free_output_dimensions(1920,1920),(720,720));
        assert_eq!(free_output_dimensions(320,180),(320,180));
        assert_eq!(free_output_dimensions(180,320),(180,320));
        for (width,height) in [(1440,810),(900,1600),(3000,800),(800,3000)] {
            let (w,h) = free_output_dimensions(width,height);
            assert!(w.max(h)<=1280 && w.min(h)<=720);
            assert!(w<=width && h<=height);
            assert_eq!(w%2,0); assert_eq!(h%2,0);
            assert!((w as f64/h as f64 - width as f64/height as f64).abs()<0.02);
        }
    }
    #[test]
    fn export_quality_downscales_without_upscaling() {
        assert_eq!(
            export_dimensions(3_840, 2_160, EditorExportQuality::Standard),
            (1_280, 720)
        );
        assert_eq!(
            export_dimensions(3_840, 2_160, EditorExportQuality::High),
            (1_920, 1_080)
        );
        assert_eq!(
            export_dimensions(1_366, 768, EditorExportQuality::High),
            (1_366, 768)
        );
        assert_eq!(
            export_dimensions(1_081, 1_921, EditorExportQuality::Original),
            (1_080, 1_920)
        );
    }
}

fn canonical_identity(path: &Path) -> PathBuf {
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    return PathBuf::from(resolved.to_string_lossy().to_lowercase());
    #[cfg(not(windows))]
    resolved
}

struct ExportWorkspace {
    path: PathBuf,
    _directory: tempfile::TempDir,
}

impl ExportWorkspace {
    fn new() -> Result<Self> {
        let directory = tempfile::Builder::new()
            .prefix(&format!("kelios-editor-export-{}-", std::process::id()))
            .tempdir()
            .context("could not reserve export workspace")?;
        Ok(Self {
            path: directory.path().to_owned(),
            _directory: directory,
        })
    }
}

#[cfg(test)]
#[test]
fn parallel_export_workspaces_have_exclusive_paths_and_cleanup_ownership() {
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(32));
    let workers: Vec<_> = (0..32)
        .map(|_| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                ExportWorkspace::new().unwrap()
            })
        })
        .collect();
    let workspaces: Vec<_> = workers.into_iter().map(|w| w.join().unwrap()).collect();
    let paths: std::collections::HashSet<_> = workspaces.iter().map(|w| w.path.clone()).collect();
    assert_eq!(paths.len(), 32);
    for (i, w) in workspaces.iter().enumerate() {
        std::fs::write(w.path.join("editor-filter.ffscript"), i.to_string()).unwrap();
    }
    for (i, w) in workspaces.iter().enumerate() {
        assert_eq!(
            std::fs::read_to_string(w.path.join("editor-filter.ffscript")).unwrap(),
            i.to_string()
        );
    }
    drop(workspaces);
    assert!(paths.iter().all(|p| !p.exists()));
}

fn publish_export(temporary: &Path, destination: &Path) -> Result<()> {
    if !destination.exists() {
        return std::fs::rename(temporary, destination)
            .with_context(|| format!("failed to publish {}", destination.display()));
    }
    let backup = destination.with_extension(format!("export-backup.{}", std::process::id()));
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(destination, &backup).with_context(|| {
        format!(
            "failed to prepare {} for replacement",
            destination.display()
        )
    })?;
    if let Err(error) = std::fs::rename(temporary, destination) {
        let _ = std::fs::rename(&backup, destination);
        return Err(error).with_context(|| format!("failed to publish {}", destination.display()));
    }
    let _ = std::fs::remove_file(backup);
    Ok(())
}

fn build_export_graph(
    context: super::editor_export_graph::ExportGraphContext<'_>,
) -> Result<(Vec<PathBuf>, String, String, Option<String>)> {
    super::editor_export_graph::build_export_graph(context)
}
