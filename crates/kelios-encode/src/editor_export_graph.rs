use super::*;
use kelios_project::{AssetKind, ProjectManifest, TrackKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};

#[path = "export_graph/audio.rs"]
mod audio;
#[path = "export_graph/media_overlays.rs"]
mod media_overlays;
#[path = "export_graph/motion.rs"]
mod motion;
#[path = "export_graph/pointer.rs"]
mod pointer;
#[path = "export_graph/transitions.rs"]
mod transitions;
#[path = "export_graph/canvas.rs"]
mod canvas;
#[path = "export_graph/pauses.rs"]
mod pauses;

use self::motion::*;
use self::pointer::*;
pub(super) use audio::append_export_audio;
use media_overlays::append_media_overlays;
use transitions::append_screen_transitions;

pub(super) struct ExportGraphContext<'a> {
    pub project: &'a ProjectManifest,
    pub assets: &'a HashMap<String, PathBuf>,
    pub size: (u32, u32),
    pub source_size: (u32, u32),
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

fn screen_resize_filter(crop: (u64, u64), scaled: (u64, u64)) -> String {
    if crop == scaled {
        String::new()
    } else {
        format!(
            ",scale={}:{}:flags=lanczos+accurate_rnd+full_chroma_int",
            scaled.0, scaled.1
        )
    }
}

pub(super) fn build_export_graph(
    context: ExportGraphContext<'_>,
) -> Result<(Vec<PathBuf>, String, String, Option<String>)> {
    let ExportGraphContext {
        project,
        assets,
        size: (width, height),
        source_size,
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
        .find(|track| track.kind == TrackKind::Screen);
    let screen_clips = screen
        .map(|track| track.clips.as_slice())
        .unwrap_or_default();
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut graph = Vec::new();
    let timeline_interactions = project.timeline_recording_interactions();
    let timeline_auto_zoom = project.timeline_auto_zoom();
    let framed_transition_endpoints = screen_clips
        .iter()
        .any(|clip| clip.transition_out.is_some_and(|effect| effect.inserted));
    let recording_ranges = project.timeline_recording_ranges();
    let mut videos = Vec::new();
    let video_adjustments = super::editor_video_adjustments::adjustment_filters(
        project.video_adjustments,
        generated_assets,
    )?;
    for (sequence, clip) in screen_clips.iter().enumerate() {
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let source_duration = clip.source_duration_ticks() as f64 / timebase;
        let time_scale = duration / source_duration;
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
        let source = if project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)
            .is_some_and(|asset| asset.kind == AssetKind::Image)
        {
            format!("[{input}:v:0]loop=loop=-1:size=1:start=0,")
        } else {
            format!("[{input}:v:0]")
        };
        graph.push(format!(
            "color=c=black:s={width}x{height}:r={fps:.6}:d={duration:.6}[{base}]"
        ));
        let clip_settings = project
            .clip_video_adjustments
            .get(&clip.id)
            .copied()
            .unwrap_or_default();
        let clip_filters = super::editor_video_adjustments::adjustment_filters_named(
            clip_settings,
            generated_assets,
            &format!("clip-adjustments-{sequence}"),
        )?;
        let mut processed_source = format!(
            "{source}trim=start={start:.6}:duration={source_duration:.6},setpts=(PTS-STARTPTS)*{time_scale:.9},fps={fps:.6}{clip_filters},"
        );
        if clip_settings.grain != 0 || clip_settings.vignette != 0 {
            let raw = format!("clipadjusted{sequence}");
            graph.push(format!("{}[{raw}]", processed_source.trim_end_matches(',')));
            let source_path = assets
                .get(&clip.asset_id)
                .context("video source is unavailable")?;
            let size = probe_media(source_path)
                .ok()
                .and_then(|probe| Some((probe.width?, probe.height?)))
                .unwrap_or(source_size);
            let label = super::editor_video_adjustments::append_spatial_filters(
                clip_settings,
                size,
                fps,
                sequence * 2,
                generated_assets,
                &mut inputs,
                &mut graph,
                raw,
            )?;
            processed_source = format!("[{label}]");
        }
        processed_source.push_str(video_adjustments.trim_start_matches(','));
        if !video_adjustments.is_empty() {
            processed_source.push(',');
        }
        if project.video_adjustments.grain != 0 || project.video_adjustments.vignette != 0 {
            let raw_label = format!("adjustedsource{sequence}");
            graph.push(format!(
                "{}[{raw_label}]",
                processed_source.trim_end_matches(',')
            ));
            let source_path = assets
                .get(&clip.asset_id)
                .context("video source is unavailable")?;
            let dimensions = probe_media(source_path)
                .ok()
                .and_then(|probe| Some((probe.width?, probe.height?)))
                .unwrap_or(source_size);
            let label = super::editor_video_adjustments::append_spatial_filters(
                project.video_adjustments,
                dimensions,
                fps,
                sequence * 2 + 1,
                generated_assets,
                &mut inputs,
                &mut graph,
                raw_label,
            )?;
            processed_source = format!("[{label}]");
        }
        let resize = screen_resize_filter((crop_width, crop_height), (scaled_width, scaled_height));
        graph.push(format!(
            "{processed_source}scale={width}:{height}:force_original_aspect_ratio=decrease:flags=lanczos+accurate_rnd+full_chroma_int,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black,crop={crop_width}:{crop_height}:{crop_x}:{crop_y}{resize},format=rgba,colorchannelmixer=aa={opacity:.4}[{content}]"
        ));
        graph.push(format!(
            "[{base}][{content}]overlay=x={x:.2}:y={y:.2}:shortest=1,format=yuv420p,setsar=1[{label}]"
        ));
        if framed_transition_endpoints
            && Some(&clip.asset_id) == project.recording_source_asset_id.as_ref()
            && let Some(plan) = timeline_auto_zoom
                .as_ref()
                .filter(|plan| !plan.segments.is_empty())
        {
            // Frame each retained clip before endpoint padding. A live zoom on
            // the joined stream would erase the outgoing framing in the gap.
            let timeline_start = clip.timeline_start_ticks as f64 / timebase;
            let time = format!("(on/{:.9}+{timeline_start:.9})", fps.max(1.0));
            let (zoom, focus_x, focus_y) = auto_zoom_state_expressions_in_window(
                plan,
                &time,
                Some((
                    clip.timeline_start_ticks,
                    clip.timeline_start_ticks.saturating_add(clip.duration_ticks),
                )),
            );
            let framed = format!("screenframed{sequence}");
            graph.push(format!("[{label}]zoompan=z='{zoom}':x='iw*({focus_x})*(1-1/zoom)':y='ih*({focus_y})*(1-1/zoom)':d=1:s={width}x{height}:fps={fps:.6}[{framed}]"));
            videos.push(format!("[{framed}]"));
        } else {
            videos.push(format!("[{label}]"));
        }
    }
    let mut video_label = String::from("screenout");
    if videos.is_empty() {
        graph.push(format!(
            "color=c=0x{:06X}:s={width}x{height}:r={fps:.6}:d={:.6},setsar=1[{video_label}]",
            project.output_canvas.background_rgb,
            project.duration_seconds()
        ));
    } else if let Some(screen) =
        screen.filter(|track| track.clips.iter().any(|clip| clip.transition_out.is_some())
            || track.clips.first().is_some_and(|clip|clip.timeline_start_ticks>0)
            || track.clips.windows(2).any(|pair|pair[0].timeline_start_ticks.saturating_add(pair[0].duration_ticks)!=pair[1].timeline_start_ticks))
    {
        append_screen_transitions(screen, timebase, fps, &videos, &mut graph, &video_label, width, height, project.output_canvas.background_rgb);
    } else if videos.len() == 1 {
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
    if let Some(plan) = timeline_auto_zoom
        .as_ref()
        .filter(|plan| !framed_transition_endpoints && !plan.segments.is_empty())
    {
        let (zoom, x, y, _, _) = auto_zoom_expressions(plan, fps);
        let visible = recording_ranges_expression(
            &recording_ranges,
            &format!("(on/{:.9})", fps.max(1.0)),
            1.0,
        );
        let zoom = format!("if({visible},{zoom},1)");
        graph.push(format!(
            "[{video_label}]zoompan=z='{zoom}':x='{x}':y='{y}':d=1:s={width}x{height}:fps={fps:.6}[screenzoomed]"
        ));
        video_label = String::from("screenzoomed");
    }
    // Fork the processed main-video stream before camera, text, captions and
    // pointer overlays: ambient fill repeats the video, never those overlays.
    let (canvas_width, canvas_height) = project.output_canvas.dimensions(width, height);
    let ambient_label = if !project.output_canvas.reels_enabled() && matches!(project.output_canvas.ambient.mode,
        kelios_project::CanvasBackgroundMode::VideoFill | kelios_project::CanvasBackgroundMode::BlurredVideo)
        && (canvas_width, canvas_height) != (width, height)
    {
        graph.push(format!(
            "[{video_label}]split=2[canvasforeground][canvasambientinput]"
        ));
        video_label = "canvasforeground".into();
        let settings = project.output_canvas.ambient;
        let strength = f64::from(settings.blur_percent) / 100.0;
        let sigma = f64::from(canvas_width.min(canvas_height)) * strength * 0.012;
        let blur = if sigma > 0.0 {
            format!(",gblur=sigma={sigma:.6}:steps=2")
        } else {
            String::new()
        };
        let gain = 1.0 - f64::from(settings.dim_percent) / 100.0;
        // RGB gblur extends its boundaries; blur never changes scale or crop.
        graph.push(format!("[canvasambientinput]scale={canvas_width}:{canvas_height}:force_original_aspect_ratio=increase:flags=lanczos,crop={canvas_width}:{canvas_height}{blur},format=rgb24,setsar=1[canvasambientdiffused]"));
        let glass = if strength > 0.0 {
            // A static, tiny sheen texture avoids evaluating a gradient for
            // every channel of every export frame. It never includes overlays.
            let path = generated_assets.join("canvas-glass-sheen.png");
            let mut image =
                tiny_skia::Pixmap::new(1, canvas_height).context("glass sheen is too large")?;
            for (y, pixel) in image.data_mut().chunks_exact_mut(4).enumerate() {
                let t = (y as f64 + 0.5) / f64::from(canvas_height);
                let alpha = (255.0 * strength * (0.10 * (1.0 - t) + 0.025 * t)).round() as u8;
                pixel.copy_from_slice(&[alpha, alpha, alpha, alpha]);
            }
            image
                .save_png(&path)
                .context("could not save glass sheen")?;
            let input = inputs.len();
            inputs.push(path);
            graph.push(format!("[{input}:v:0]loop=loop=-1:size=1:start=0,setpts=N/{fps:.9}/TB,scale={canvas_width}:{canvas_height}:flags=neighbor,format=rgba[canvasglasssheen]"));
            graph.push("[canvasambientdiffused][canvasglasssheen]overlay=0:0:shortest=1:format=rgb[canvasglass]".into());
            "canvasglass"
        } else {
            "canvasambientdiffused"
        };
        graph.push(format!(
            "[{glass}]lutrgb=r='val*{gain:.6}':g='val*{gain:.6}':b='val*{gain:.6}'[canvasambient]"
        ));
        Some("canvasambient")
    } else {
        None
    };
    append_media_overlays(
        project,
        assets,
        (width, height),
        timebase,
        &mut inputs,
        &mut indices,
        &mut graph,
        &mut video_label,
    )?;
    for (sequence, clip) in project
        .tracks
        .iter()
        .filter(|track| matches!(track.kind, TrackKind::Camera | TrackKind::Media) && !track.muted
            && (track.kind!=TrackKind::Camera || !project.output_canvas.reels_enabled()))
        .flat_map(|track| {
            track.clips.iter().filter(move |clip| {
                track.kind == TrackKind::Camera || clip.visual.composition.is_some()
            })
        })
        .enumerate()
    {
        let rect = clip.visual.composition.unwrap_or_else(|| {
            kelios_project::default_camera_composition(
                clip.visual.mask,
                f64::from(width) / f64::from(height.max(1)),
            )
        });
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let timeline = clip.timeline_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let source_duration = clip.source_duration_ticks() as f64 / timebase;
        let time_scale = duration / source_duration;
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
            ",format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lte(pow(X-W/2,2)+pow(Y-H/2,2),pow(min(W,H)/2,2)),alpha(X,Y),0)' "
        } else {
            ""
        };
        let opacity = f64::from(clip.visual.opacity_milli) / 1_000.0;
        graph.push(format!("[{input}:v:0]trim=start={start:.6}:duration={source_duration:.6},setpts=(PTS-STARTPTS)*{time_scale:.9}+{timeline:.6}/TB,scale={camera_width}:{camera_height}:force_original_aspect_ratio=increase,crop={camera_width}:{camera_height}{circle_mask},colorchannelmixer=aa={opacity:.4}[{camera}]"));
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
            "[{video_label}][annotations]overlay=0:0:format=rgb:eof_action=pass[annotated]"
        ));
        video_label = String::from("annotated");
    }
    if project.pointer_overlay {
        let pixel_scale = (f64::from(width) / f64::from(source_size.0.max(1)))
            .min(f64::from(height) / f64::from(source_size.1.max(1)));
        append_pointer_overlays(
            project,
            &timeline_interactions,
            timeline_auto_zoom.as_ref(),
            &recording_ranges,
            fps,
            pixel_scale,
            generated_assets,
            &mut inputs,
            &mut graph,
            &mut video_label,
        )?;
    }
    append_region_blurs(project,(width,height),timebase,&mut graph,&mut video_label);
    canvas::append_canvas_output(canvas::CanvasOutputContext {project,assets,source_size:(width,height),fps,
        generated:generated_assets,cancel},ambient_label,&mut inputs,&mut graph,&mut video_label)?;
    if super::editor_caption_export::prepare_caption_script(
        project,
        (canvas_width, canvas_height),
        generated_assets,
    )? {
        graph.push(format!(
            "[{video_label}]ass=filename=captions.ass[captioned]"
        ));
        video_label = String::from("captioned");
    }
    let mut audio_label = append_export_audio(project, assets, &mut inputs, &mut indices, &mut graph)?;
    pauses::append_pauses(project,&mut graph,&mut video_label,&mut audio_label);
    Ok((
        inputs,
        graph.join(";"),
        format!("[{video_label}]"),
        audio_label,
    ))
}

/// Blur the composed frame before captions and output-canvas framing. Sampling
/// the full frame before cropping avoids sharp seams at the region boundaries.
fn append_region_blurs(project:&ProjectManifest,size:(u32,u32),timebase:f64,graph:&mut Vec<String>,label:&mut String) {
    let (width,height)=size;
    for (index,clip) in project.tracks.iter().filter(|t|t.kind==TrackKind::Stickers && !t.muted).flat_map(|t|&t.clips).filter(|c|c.visual.region_blur.is_some()).enumerate() {
        let blur=clip.visual.region_blur.unwrap();
        let [x,y,w,h]=clip.visual.blur_rect_milli().unwrap();
        let x=((f64::from(x)*f64::from(width)/1000.0).round() as u32).min(width.saturating_sub(1));
        let y=((f64::from(y)*f64::from(height)/1000.0).round() as u32).min(height.saturating_sub(1));
        let w=((f64::from(w)*f64::from(width)/1000.0).round() as u32).max(1).min(width-x);
        let h=((f64::from(h)*f64::from(height)/1000.0).round() as u32).max(1).min(height-y);
        let sigma=f64::from(width)*f64::from(blur.strength_percent)/5000.0;
        let start=clip.timeline_start_ticks as f64/timebase;
        let end=clip.timeline_start_ticks.saturating_add(clip.duration_ticks) as f64/timebase;
        let next=format!("regionblur{index}");
        graph.push(format!("[{label}]format=gbrp,split=2[blurbase{index}][blursample{index}];[blursample{index}]gblur=sigma={sigma:.6}:steps=2:enable='gte(t,{start:.6})*lt(t,{end:.6})',crop={w}:{h}:{x}:{y}:exact=1[blurpatch{index}];[blurbase{index}][blurpatch{index}]overlay={x}:{y}:enable='gte(t,{start:.6})*lt(t,{end:.6})':format=rgb:eof_action=pass[{next}]"));
        *label=next;
    }
}

fn ticks_seconds(ticks: u64) -> f64 {
    ticks as f64 / f64::from(kelios_project::TIMELINE_TICKS_PER_SECOND)
}

#[cfg(test)]
mod tests {
    #[test]
    fn recorded_cursor_size_scales_export_sprite_without_moving_hotspot() {
        let mut project = ProjectManifest::new("cursor-size", 1.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.pointer_overlay = true;
        project.interactions.push(kelios_project::InteractionEvent {
            at_ticks: 0, kind: kelios_project::InteractionKind::CursorMove,
            x: 5000, y: 5000, cursor: kelios_project::CursorAppearance::Arrow,
        });
        let temporary = std::env::temp_dir().join(format!("kelios-cursor-size-test-{}", std::process::id()));
        let assets = HashMap::from([(String::from("asset-screen"), PathBuf::from("screen.mp4"))]);
        for (percent, pixels) in [(50, 16), (100, 32), (200, 64)] {
            project.cursor_size_percent = percent;
            let (_, graph, _, _) = build_export_graph(ExportGraphContext {
                project: &project, assets: &assets, size: (320, 180), source_size: (320, 180), fps: 30.0,
                generated_assets: &temporary, cancel: &AtomicBool::new(false), progress_milli: &AtomicU64::new(0),
            }).unwrap();
            assert!(graph.contains(&format!("scale=w='max(2,{pixels}*")), "{graph}");
            // Position remains tied to the sprite's hotspot fraction, not a
            // fixed offset that would drift when the image size changes.
            assert!(graph.contains("overlay_w*0.156250"), "{graph}");
        }
        let _ = std::fs::remove_dir_all(temporary);
    }
    #[test]
    fn screen_resize_skips_identity_and_uses_high_quality_sampling() {
        assert!(super::screen_resize_filter((1920, 1080), (1920, 1080)).is_empty());
        assert_eq!(
            super::screen_resize_filter((1920, 1080), (1280, 720)),
            ",scale=1280:720:flags=lanczos+accurate_rnd+full_chroma_int"
        );
    }
    use super::*;

    #[test]
    fn long_drag_expression_uses_script_and_balanced_terms_without_parser_depth_failure() {
        use kelios_project::*;
        use std::io::Write;
        let points: Vec<_> = (0..600u64).map(|index| AutoZoomFramingPoint {
            at_ticks: index * 10_000, x: (1000 + index * 10) as u16,
            y: 5000, scale_milli: (1600 - index / 2) as u16, glide_ticks: 120_000,
        }).collect();
        let (scale, x, _) = auto_zoom_framing_expressions(&points, "T", AutoZoomMotion::Smooth);
        let mut script = tempfile::NamedTempFile::new().unwrap();
        write!(script, "[0:v]setpts=PTS+2/TB,format=gray,geq=lum='255*if(eq(X\\,0)\\,({scale})/4\\,{x})'[out]").unwrap();
        let output = ffmpeg_command().args(["-v", "error", "-f", "lavfi", "-i", "color=s=2x2:r=10:d=0.1", "-filter_complex_script"])
            .arg(script.path()).args(["-map", "[out]", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(output.stdout.len(), 4);
        let expected = auto_zoom_framing_transitions(&points, AutoZoomMotion::Smooth)
            .take_while(|t| t.start_ticks <= 2_000_000).last().unwrap().transform_at(2_000_000, AutoZoomMotion::Smooth);
        assert!((f64::from(output.stdout[0]) - expected.scale / 4.0 * 255.0).abs() <= 1.1);
        assert!((f64::from(output.stdout[1]) - expected.focus_x * 255.0).abs() <= 1.1);
    }

    #[test]
    fn ffmpeg_drag_scale_and_focus_match_preview_after_speed_changes() {
        use kelios_project::*;
        for motion in [AutoZoomMotion::Smooth, AutoZoomMotion::Responsive] {
            let mut source = ProjectManifest::new("drag-parity", 3.0, 60);
            source.add_recording_track(TrackKind::Screen, "screen.mp4");
            source.interactions = [(100_000, InteractionKind::PointerDown, 1000, 1000),
                (100_000, InteractionKind::Click, 1000, 1000),
                (400_000, InteractionKind::CursorMove, 5000, 6000),
                (500_000, InteractionKind::CursorMove, 8500, 9500),
                (600_000, InteractionKind::PointerUp, 8500, 9500),
                (1_000_000, InteractionKind::CursorMove, 1000, 1000),
                (1_200_000, InteractionKind::Click, 4000, 4000)].into_iter()
                .map(|(at_ticks, kind, x, y)| InteractionEvent { at_ticks, kind, x, y, cursor: CursorAppearance::Arrow }).collect();
            source.auto_zoom = AutoZoomPlan::generate(AutoZoomSettings { motion, ..Default::default() }, &source.interactions, source.duration_ticks);
            for speed in [250u16, 500, 1000, 2000, 3000] {
                let mut project = source.clone();
                project.apply_edit(EditOperation::SetTrackSpeed { track_id: "track-screen".into(), speed_milli: speed }).unwrap();
                let plan = project.timeline_auto_zoom().unwrap();
                let (scale, x, y) = auto_zoom_state_expressions(&plan, "T");
                let filter = format!("format=gray,geq=lum='255*if(eq(Y\\,0)\\,if(eq(X\\,0)\\,({scale})/4\\,{x})\\,{y})'");
                let count = (project.duration_seconds() * 100.0).ceil() as usize;
                let output = ffmpeg_command().args(["-v", "error", "-f", "lavfi", "-i", "color=s=2x2:r=100:d=13",
                    "-vf", &filter, "-frames:v", &count.to_string(), "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
                    .output().expect("FFmpeg required for drag parity qualification");
                assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
                assert_eq!(output.stdout.len(), count * 4);
                for (frame, pixels) in output.stdout.chunks_exact(4).enumerate() {
                    let expected = plan.transform_at(frame as u64 * 10_000);
                    for (axis, value) in [expected.scale / 4.0, expected.focus_x, expected.focus_y].into_iter().enumerate() {
                        assert!((f64::from(pixels[axis]) - value * 255.0).abs() <= 1.1,
                            "axis={axis} frame={frame} motion={motion:?} speed={speed}");
                    }
                }
            }
        }
    }

    #[test]
    fn ffmpeg_burst_focus_matches_preview_at_all_supported_speeds() {
        use kelios_project::{AutoZoomFocusPoint, AutoZoomMotion, auto_zoom_focus_transitions};
        let original = [AutoZoomFocusPoint { at_ticks: 100_000, x: 1000, y: 9000 },
            AutoZoomFocusPoint { at_ticks: 700_000, x: 9000, y: 1000 },
            AutoZoomFocusPoint { at_ticks: 790_000, x: 2000, y: 8000 },
            AutoZoomFocusPoint { at_ticks: 850_000, x: 8000, y: 2000 }];
        for speed in [250u64, 500, 1000, 2000, 3000] {
            let retime = |t: u64| (t * 1000 + speed / 2) / speed;
            let points: Vec<_> = original.iter().map(|p| AutoZoomFocusPoint { at_ticks: retime(p.at_ticks), ..*p }).collect();
            for motion in [AutoZoomMotion::Smooth, AutoZoomMotion::Responsive] {
                let glide = retime(motion.focus_glide_ticks());
                let x = auto_zoom_focus_expression(&points, "T", true, motion, glide);
                let y = auto_zoom_focus_expression(&points, "T", false, motion, glide);
                // Two gray pixels expose FFmpeg's evaluated x/y coordinates.
                let filter = format!("format=gray,geq=lum='255*if(eq(X\\,0)\\,{x}\\,{y})'");
                let output = ffmpeg_command().args(["-v", "error", "-f", "lavfi", "-i", "color=s=2x2:r=100:d=5",
                    "-vf", &filter, "-frames:v", "500", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
                    .output().expect("FFmpeg is required for export parity qualification");
                assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
                assert_eq!(output.stdout.len(), 2000);
                for (frame, pixels) in output.stdout.chunks_exact(4).enumerate() {
                    let at = frame as u64 * 10_000;
                    let expected = auto_zoom_focus_transitions(&points, motion, glide)
                        .take_while(|t| t.start_ticks <= at).last()
                        .map_or((0.1, 0.9), |t| t.position_at(at, motion));
                    assert!((f64::from(pixels[0]) - expected.0 * 255.0).abs() <= 1.1, "x frame {frame}, speed {speed}, {motion:?}");
                    assert!((f64::from(pixels[1]) - expected.1 * 255.0).abs() <= 1.1, "y frame {frame}, speed {speed}, {motion:?}");
                }
            }
        }
    }

    #[test]
    fn pointer_zoom_expressions_include_only_overlapping_segments() {
        let interactions = (0..50)
            .map(|index| kelios_project::InteractionEvent {
                at_ticks: 1_000_000 + index * 4_000_000,
                kind: kelios_project::InteractionKind::Click,
                x: 5_000,
                y: 5_000,
                cursor: kelios_project::CursorAppearance::Arrow,
            })
            .collect::<Vec<_>>();
        let plan = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &interactions,
            202_000_000,
        )
        .unwrap();

        let full = auto_zoom_state_expressions(&plan, "t");
        let local = auto_zoom_state_expressions_in_window(&plan, "t", Some((1_000_000, 1_450_000)));
        assert!(local.0.contains("1.040000000"));
        assert!(!local.0.contains("5.040000000"));
        assert!(full.0.len() > local.0.len() * 10);
        assert!(full.1.len() > local.1.len() * 10);
    }

    #[test]
    fn cursor_expression_interpolates_motion_and_holds_idle_gaps() {
        let short_motion = [
            kelios_project::AutoZoomFocusPoint {
                at_ticks: 0,
                x: 1_000,
                y: 1_000,
            },
            kelios_project::AutoZoomFocusPoint {
                at_ticks: 50_000,
                x: 9_000,
                y: 9_000,
            },
        ];
        let idle_gap = [
            short_motion[0],
            kelios_project::AutoZoomFocusPoint {
                at_ticks: 500_000,
                ..short_motion[1]
            },
        ];

        assert!(focus_expression(&short_motion, "t", true).contains("+0.800000*"));
        assert!(!focus_expression(&idle_gap, "t", true).contains("+0.800000*"));
    }

    #[test]
    fn exported_focus_glide_uses_retimed_segment_duration() {
        let points = [
            kelios_project::AutoZoomFocusPoint {
                at_ticks: 500_000,
                x: 1000,
                y: 1000,
            },
            kelios_project::AutoZoomFocusPoint {
                at_ticks: 1_900_000,
                x: 9000,
                y: 9000,
            },
        ];
        let mut plan = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &[kelios_project::InteractionEvent {
                at_ticks: 500_000,
                kind: kelios_project::InteractionKind::Click,
                x: 1000,
                y: 1000,
                cursor: kelios_project::CursorAppearance::Arrow,
            }],
            3_000_000,
        )
        .unwrap();
        plan.segments[0].focus = points.to_vec();
        plan.segments[0].focus_glide_ticks = Some(300_000);
        let fast = auto_zoom_state_expressions(&plan, "t");
        assert!(fast.1.contains("0.300000000"));
        assert!(fast.2.contains("0.300000000"));
        plan.segments[0].focus_glide_ticks = None;
        let legacy = auto_zoom_state_expressions(&plan, "t");
        assert!(legacy.1.contains("0.320000000"));
        assert_ne!(fast.1, legacy.1);
    }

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
            source_size: (320, 180),
            fps: 30.0,
            generated_assets: &temporary,
            cancel: &AtomicBool::new(false),
            progress_milli: &AtomicU64::new(0),
        })
        .unwrap();

        assert!(graph.contains("force_original_aspect_ratio=increase,crop=78:78"));
        assert!(!graph.contains("scale=78:78,format=rgba"));
    }

    #[test]
    fn auto_zoom_is_composited_before_camera_overlays() {
        let mut project = ProjectManifest::new("zoom-graph", 3.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.interactions = vec![kelios_project::InteractionEvent {
            at_ticks: 1_000_000,
            kind: kelios_project::InteractionKind::Click,
            x: 7_500,
            y: 2_500,
            cursor: kelios_project::CursorAppearance::Arrow,
        }];
        project.auto_zoom = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        let assets = HashMap::from([(String::from("asset-screen"), PathBuf::from("screen.mp4"))]);
        let temporary = std::env::temp_dir().join("kelios-auto-zoom-graph-test");
        let (_, graph, _, _) = build_export_graph(ExportGraphContext {
            project: &project,
            assets: &assets,
            size: (320, 180),
            source_size: (320, 180),
            fps: 30.0,
            generated_assets: &temporary,
            cancel: &AtomicBool::new(false),
            progress_milli: &AtomicU64::new(0),
        })
        .unwrap();
        assert!(graph.contains("[screenpadded]zoompan="));
        assert!(graph.contains("[screenzoomed]"));
    }

    #[test]
    fn recording_overlays_are_bounded_to_original_screen_clips() {
        let mut project = ProjectManifest::new("overlay-ownership", 3.0, 30);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project.interactions = vec![
            kelios_project::InteractionEvent {
                at_ticks: 500_000,
                kind: kelios_project::InteractionKind::CursorMove,
                x: 2_000,
                y: 3_000,
                cursor: kelios_project::CursorAppearance::Arrow,
            },
            kelios_project::InteractionEvent {
                at_ticks: 1_000_000,
                kind: kelios_project::InteractionKind::Click,
                x: 4_000,
                y: 5_000,
                cursor: kelios_project::CursorAppearance::Arrow,
            },
        ];
        project.pointer_overlay = true;
        project.auto_zoom = kelios_project::AutoZoomPlan::generate(
            kelios_project::AutoZoomSettings::default(),
            &project.interactions,
            project.duration_ticks,
        );
        project.assets.push(kelios_project::ProjectAsset {
            id: String::from("asset-slide"),
            kind: AssetKind::Image,
            display_name: Some(String::from("slide.png")),
            is_element: false,
            generated: false,
            relative_path: String::from("slide.png"),
            duration_ticks: 2_000_000,
            waveform: None,
        });
        project
            .apply_edit(kelios_project::EditOperation::AppendAssetToVideoTrack {
                asset_id: String::from("asset-slide"),
            })
            .unwrap();
        let assets = HashMap::from([
            (String::from("asset-screen"), PathBuf::from("screen.mp4")),
            (String::from("asset-slide"), PathBuf::from("slide.png")),
        ]);
        let temporary = std::env::temp_dir().join("kelios-overlay-ownership-test");
        let (_, graph, _, _) = build_export_graph(ExportGraphContext {
            project: &project,
            assets: &assets,
            size: (320, 180),
            source_size: (320, 180),
            fps: 30.0,
            generated_assets: &temporary,
            cancel: &AtomicBool::new(false),
            progress_milli: &AtomicU64::new(0),
        })
        .unwrap();

        assert!(graph.contains("lt(t\\,3.000000000)"));
        assert!(!graph.contains("lt(t\\,5.000000000)"));
    }
}
