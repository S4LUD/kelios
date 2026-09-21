use super::*;
use kelios_project::{AssetKind, ProjectManifest, TrackKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};

pub(super) struct ExportGraphContext<'a> {
    pub project: &'a ProjectManifest,
    pub assets: &'a HashMap<String, PathBuf>,
    pub size: (u32, u32),
    pub fps: f64,
    pub generated_assets: &'a Path,
    pub cancel: &'a AtomicBool,
    pub progress_milli: &'a AtomicU64,
}

fn input_for(
    asset_id: &str,
    assets: &HashMap<String, PathBuf>,
    inputs: &mut Vec<PathBuf>,
    indices: &mut HashMap<String, usize>,
) -> Result<usize> {
    if let Some(index) = indices.get(asset_id) {
        return Ok(*index);
    }
    let path = assets
        .get(asset_id)
        .with_context(|| format!("asset {asset_id} is unavailable"))?;
    let index = inputs.len();
    inputs.push(path.clone());
    indices.insert(asset_id.to_owned(), index);
    Ok(index)
}

pub(super) fn build_export_graph(
    context: ExportGraphContext<'_>,
) -> Result<(Vec<PathBuf>, String, String, Option<String>)> {
    let ExportGraphContext {
        project,
        assets,
        size: (width, height),
        fps,
        generated_assets,
        cancel,
        progress_milli,
    } = context;
    let mut inputs = Vec::new();
    let mut indices = HashMap::<String, usize>::new();
    let screen = project
        .tracks
        .iter()
        .find(|track| track.kind == TrackKind::Screen)
        .context("screen track is unavailable")?;
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut graph = Vec::new();
    let mut videos = Vec::new();
    for (sequence, clip) in screen.clips.iter().enumerate() {
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let content = format!("screencontent{sequence}");
        let base = format!("screenbase{sequence}");
        let label = format!("screen{sequence}");
        let visual = clip.visual;
        let crop_x = u64::from(width) * u64::from(visual.crop_left) / 10_000;
        let crop_y = u64::from(height) * u64::from(visual.crop_top) / 10_000;
        let crop_width = (u64::from(width)
            * u64::from(10_000u16.saturating_sub(visual.crop_left + visual.crop_right))
            / 10_000)
            .max(2);
        let crop_height = (u64::from(height)
            * u64::from(10_000u16.saturating_sub(visual.crop_top + visual.crop_bottom))
            / 10_000)
            .max(2);
        let scale = f64::from(visual.scale_milli) / 1_000.0;
        let scaled_width = (crop_width as f64 * scale).round().max(2.0) as u64 & !1;
        let scaled_height = (crop_height as f64 * scale).round().max(2.0) as u64 & !1;
        let original_width = f64::from(width) * scale;
        let original_height = f64::from(height) * scale;
        let x = (f64::from(width) - original_width) * 0.5
            + f64::from(width) * f64::from(visual.position_x_milli) / 1_000.0
            + crop_x as f64 * scale;
        let y = (f64::from(height) - original_height) * 0.5
            + f64::from(height) * f64::from(visual.position_y_milli) / 1_000.0
            + crop_y as f64 * scale;
        let opacity = f64::from(visual.opacity_milli) / 1_000.0;
        graph.push(format!(
            "color=c=black:s={width}x{height}:r={fps:.6}:d={duration:.6}[{base}]"
        ));
        graph.push(format!(
            "[{input}:v:0]trim=start={start:.6}:duration={duration:.6},setpts=PTS-STARTPTS,fps={fps:.6},scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black,crop={crop_width}:{crop_height}:{crop_x}:{crop_y},scale={scaled_width}:{scaled_height},format=rgba,colorchannelmixer=aa={opacity:.4}[{content}]"
        ));
        graph.push(format!(
            "[{base}][{content}]overlay=x={x:.2}:y={y:.2}:shortest=1,format=yuv420p,setsar=1[{label}]"
        ));
        videos.push(format!("[{label}]"));
    }
    let mut video_label = String::from("screenout");
    if videos.len() == 1 {
        graph.push(format!("{}null[{video_label}]", videos[0]));
    } else {
        graph.push(format!(
            "{}concat=n={}:v=1:a=0[{video_label}]",
            videos.join(""),
            videos.len()
        ));
    }
    graph.push(format!(
        "[{video_label}]tpad=stop_mode=add:stop_duration={:.6}:color=black,trim=duration={:.6}[screenpadded]",
        project.duration_seconds(),
        project.duration_seconds()
    ));
    video_label = String::from("screenpadded");
    for (sequence, clip) in project
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Camera)
        .flat_map(|track| &track.clips)
        .enumerate()
    {
        let Some(rect) = clip.visual.composition else {
            continue;
        };
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let timeline = clip.timeline_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let camera = format!("camera{sequence}");
        let next = format!("video{sequence}");
        let mut camera_width = (u64::from(width) * u64::from(rect.width_milli) / 1_000).max(2) & !1;
        let mut camera_height =
            (u64::from(height) * u64::from(rect.height_milli) / 1_000).max(2) & !1;
        let is_circle = clip.visual.mask == kelios_project::VisualMask::Circle;
        if is_circle {
            let side = camera_width.min(camera_height);
            camera_width = side;
            camera_height = side;
        }
        let x = u64::from(width) * u64::from(rect.x_milli) / 1_000;
        let y = u64::from(height) * u64::from(rect.y_milli) / 1_000;
        let circle_mask = if is_circle {
            ",format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lte(pow(X-W/2,2)+pow(Y-H/2,2),pow(min(W,H)/2,2)),255,0)' "
        } else {
            ""
        };
        let opacity = f64::from(clip.visual.opacity_milli) / 1_000.0;
        graph.push(format!("[{input}:v:0]trim=start={start:.6}:duration={duration:.6},setpts=PTS-STARTPTS+{timeline:.6}/TB,scale={camera_width}:{camera_height}:force_original_aspect_ratio=increase,crop={camera_width}:{camera_height}{circle_mask},colorchannelmixer=aa={opacity:.4}[{camera}]"));
        graph.push(format!("[{video_label}][{camera}]overlay={x}:{y}:enable='between(t,{timeline:.6},{:.6})':eof_action=pass[{next}]", timeline + duration));
        video_label = next;
    }
    if let Some(annotation_path) = super::editor_annotation_export::prepare_annotation_input(
        project,
        assets,
        width,
        height,
        generated_assets,
        cancel,
        progress_milli,
    )? {
        let input = inputs.len();
        inputs.push(annotation_path);
        graph.push(format!(
            "[{input}:v:0]fps={fps:.6},scale={width}:{height},format=rgba[annotations]"
        ));
        graph.push(format!(
            "[{video_label}][annotations]overlay=0:0:eof_action=pass[annotated]"
        ));
        video_label = String::from("annotated");
    }
    let mut audio = Vec::new();
    for (sequence, (track, clip)) in project
        .tracks
        .iter()
        .filter(|track| {
            matches!(
                track.kind,
                TrackKind::Microphone
                    | TrackKind::SystemAudio
                    | TrackKind::SoundEffects
                    | TrackKind::GeneratedVoice
            )
        })
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .enumerate()
    {
        if track.muted || clip.audio.muted {
            continue;
        }
        let asset = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id);
        if asset.is_none_or(|asset| asset.kind != AssetKind::Audio) {
            continue;
        }
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let delay = clip.timeline_start_ticks.saturating_mul(1_000)
            / project.timebase.ticks_per_second.max(1) as u64;
        let gain = f64::from(clip.audio.gain_milli) / 1_000.0;
        let label = format!("audio{sequence}");
        graph.push(format!("[{input}:a:0]atrim=start={start:.6}:duration={duration:.6},asetpts=PTS-STARTPTS,volume={gain:.4},adelay={delay}:all=1[{label}]"));
        audio.push(format!("[{label}]"));
    }
    let audio_label = (!audio.is_empty()).then(|| {
        graph.push(format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0,atrim=duration={:.6}[audioout]",
            audio.join(""),
            audio.len(),
            project.duration_seconds()
        ));
        String::from("[audioout]")
    });
    Ok((
        inputs,
        graph.join(";"),
        format!("[{video_label}]"),
        audio_label,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_scaling_preserves_aspect_ratio_before_cropping() {
        let mut project = ProjectManifest::new("camera-graph", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.add_recording_track(TrackKind::Camera, "camera.mp4");
        project.set_camera_composition(Some(kelios_project::CompositionRect {
            x_milli: 700,
            y_milli: 700,
            width_milli: 250,
            height_milli: 444,
        }));
        project.set_camera_mask(kelios_project::VisualMask::Circle);
        let assets = HashMap::from([
            (String::from("asset-screen"), PathBuf::from("screen.mp4")),
            (String::from("asset-camera"), PathBuf::from("camera.mp4")),
        ]);
        let temporary = std::env::temp_dir().join("kelios-camera-graph-test");
        let (_, graph, _, _) = build_export_graph(ExportGraphContext {
            project: &project,
            assets: &assets,
            size: (320, 180),
            fps: 30.0,
            generated_assets: &temporary,
            cancel: &AtomicBool::new(false),
            progress_milli: &AtomicU64::new(0),
        })
        .unwrap();

        assert!(graph.contains("force_original_aspect_ratio=increase,crop=78:78"));
        assert!(!graph.contains("scale=78:78,format=rgba"));
    }
}
