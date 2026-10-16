use super::*;
use kelios_project::{AssetKind, ProjectManifest, TrackKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64};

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

fn atempo_filters(mut rate: f64) -> String {
    let mut filters = String::new();
    while rate > 2.0 {
        filters.push_str(",atempo=2.0");
        rate /= 2.0;
    }
    while rate < 0.5 {
        filters.push_str(",atempo=0.5");
        rate /= 0.5;
    }
    if (rate - 1.0).abs() > 0.000_001 {
        filters.push_str(&format!(",atempo={rate:.9}"));
    }
    filters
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
    let screen_clips=screen.map(|track|track.clips.as_slice()).unwrap_or_default();
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut graph = Vec::new();
    let timeline_interactions = project.timeline_recording_interactions();
    let timeline_auto_zoom = project.timeline_auto_zoom();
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
        let clip_settings=project.clip_video_adjustments.get(&clip.id).copied().unwrap_or_default();
        let clip_filters=super::editor_video_adjustments::adjustment_filters_named(clip_settings,generated_assets,&format!("clip-adjustments-{sequence}"))?;
        let mut processed_source = format!(
            "{source}trim=start={start:.6}:duration={source_duration:.6},setpts=(PTS-STARTPTS)*{time_scale:.9},fps={fps:.6}{clip_filters},"
        );
        if clip_settings.grain!=0 || clip_settings.vignette!=0 {
            let raw=format!("clipadjusted{sequence}");
            graph.push(format!("{}[{raw}]",processed_source.trim_end_matches(',')));
            let source_path=assets.get(&clip.asset_id).context("video source is unavailable")?;
            let size=probe_media(source_path).ok().and_then(|probe|Some((probe.width?,probe.height?))).unwrap_or(source_size);
            let label=super::editor_video_adjustments::append_spatial_filters(clip_settings,size,fps,sequence*2,generated_assets,&mut inputs,&mut graph,raw)?;
            processed_source=format!("[{label}]");
        }
        processed_source.push_str(video_adjustments.trim_start_matches(','));
        if !video_adjustments.is_empty(){processed_source.push(',');}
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
                sequence*2+1,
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
        videos.push(format!("[{label}]"));
    }
    let mut video_label = String::from("screenout");
    if videos.is_empty() {
        graph.push(format!("color=c=0x{:06X}:s={width}x{height}:r={fps:.6}:d={:.6},setsar=1[{video_label}]",
            project.output_canvas.background_rgb,project.duration_seconds()));
    } else if let Some(screen)=screen.filter(|track|track.clips.iter().any(|clip|clip.transition_out.is_some())) {
        append_screen_transitions(screen,timebase,fps,&videos,&mut graph,&video_label);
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
        .filter(|plan| !plan.segments.is_empty())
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
    let ambient_label = if project.output_canvas.ambient.mode != kelios_project::CanvasBackgroundMode::Color
        && (canvas_width,canvas_height)!=(width,height) {
        graph.push(format!("[{video_label}]split=2[canvasforeground][canvasambientinput]"));
        video_label="canvasforeground".into();
        let settings=project.output_canvas.ambient;
        let strength=f64::from(settings.blur_percent)/100.0;
        let sigma=f64::from(canvas_width.min(canvas_height))*strength*0.012;
        let blur=if sigma>0.0 {format!(",gblur=sigma={sigma:.6}:steps=2")}else{String::new()};
        let gain=1.0-f64::from(settings.dim_percent)/100.0;
        // RGB gblur extends its boundaries; blur never changes scale or crop.
        graph.push(format!("[canvasambientinput]scale={canvas_width}:{canvas_height}:force_original_aspect_ratio=increase:flags=lanczos,crop={canvas_width}:{canvas_height}{blur},format=rgb24,setsar=1[canvasambientdiffused]"));
        let glass=if strength>0.0 {
            // A static, tiny sheen texture avoids evaluating a gradient for
            // every channel of every export frame. It never includes overlays.
            let path=generated_assets.join("canvas-glass-sheen.png");
            let mut image=tiny_skia::Pixmap::new(1,canvas_height).context("glass sheen is too large")?;
            for (y,pixel) in image.data_mut().chunks_exact_mut(4).enumerate() {
                let t=(y as f64+0.5)/f64::from(canvas_height);
                let alpha=(255.0*strength*(0.10*(1.0-t)+0.025*t)).round() as u8;
                pixel.copy_from_slice(&[alpha,alpha,alpha,alpha]);
            }
            image.save_png(&path).context("could not save glass sheen")?;
            let input=inputs.len();inputs.push(path);
            graph.push(format!("[{input}:v:0]loop=loop=-1:size=1:start=0,setpts=N/{fps:.9}/TB,scale={canvas_width}:{canvas_height}:flags=neighbor,format=rgba[canvasglasssheen]"));
            graph.push("[canvasambientdiffused][canvasglasssheen]overlay=0:0:shortest=1:format=rgb[canvasglass]".into());
            "canvasglass"
        } else {"canvasambientdiffused"};
        graph.push(format!("[{glass}]lutrgb=r='val*{gain:.6}':g='val*{gain:.6}':b='val*{gain:.6}'[canvasambient]"));
        Some("canvasambient")
    }else{None};
    for (sequence, clip) in project
        .tracks
        .iter()
        .filter(|track| matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted)
        .flat_map(|track|track.clips.iter().filter(move |clip|track.kind!=TrackKind::Media || clip.visual.composition.is_none()))
        .enumerate()
    {
        let Some(asset) = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)
        else {
            continue;
        };
        if !matches!(asset.kind, AssetKind::Video | AssetKind::Image) {
            continue;
        }
        let input = input_for(&clip.asset_id, assets, &mut inputs, &mut indices)?;
        let start = clip.source_start_ticks as f64 / timebase;
        let timeline = clip.timeline_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let source_duration = clip.source_duration_ticks() as f64 / timebase;
        let time_scale = duration / source_duration;
        let visual = clip.visual;
        let scale = f64::from(visual.scale_milli) / 1_000.0;
        let target_width = (f64::from(width) * scale).round().max(2.0) as u64 & !1;
        let crop_width =
            f64::from(10_000u16.saturating_sub(visual.crop_left + visual.crop_right)) / 10_000.0;
        let crop_height =
            f64::from(10_000u16.saturating_sub(visual.crop_top + visual.crop_bottom)) / 10_000.0;
        let crop_x = f64::from(visual.crop_left) / 10_000.0;
        let crop_y = f64::from(visual.crop_top) / 10_000.0;
        let x_offset = f64::from(width) * f64::from(visual.position_x_milli) / 1_000.0;
        let y_offset = f64::from(height) * f64::from(visual.position_y_milli) / 1_000.0;
        let opacity = f64::from(visual.opacity_milli) / 1_000.0;
        let is_element = project.tracks.iter().any(|track| {
            track.kind == TrackKind::Stickers && track.clips.iter().any(|item| item.id == clip.id)
        });
        let animation_duration =
            visual.animation_duration_ticks.min(clip.duration_ticks) as f64 / timebase;
        let end = timeline + duration;
        let mut animation_filters = String::new();
        let mut animated_y = format!("(main_h-overlay_h)/2+{y_offset:.3}");
        if is_element && animation_duration > 0.0 {
            if visual.entrance_animation == kelios_project::ElementAnimation::Fade {
                animation_filters.push_str(&format!(
                    ",fade=t=in:st={timeline:.6}:d={animation_duration:.6}:alpha=1"
                ));
            }
            if visual.exit_animation == kelios_project::ElementAnimation::Fade {
                animation_filters.push_str(&format!(
                    ",fade=t=out:st={:.6}:d={animation_duration:.6}:alpha=1",
                    end - animation_duration
                ));
            }
            if visual.entrance_animation == kelios_project::ElementAnimation::SlideUp {
                animated_y = format!(
                    r"({animated_y})+if(lt(t\,{:.6})\,main_h*0.12*(1-(t-{timeline:.6})/{animation_duration:.6})\,0)",
                    timeline + animation_duration
                );
            }
            if visual.exit_animation == kelios_project::ElementAnimation::SlideUp {
                animated_y = format!(
                    r"({animated_y})+if(gt(t\,{:.6})\,main_h*0.12*(1-(({end:.6}-t)/{animation_duration:.6}))\,0)",
                    end - animation_duration
                );
            }
            let scale_animation = visual.entrance_animation
                == kelios_project::ElementAnimation::Scale
                || visual.exit_animation == kelios_project::ElementAnimation::Scale;
            if scale_animation {
                let entrance = if visual.entrance_animation
                    == kelios_project::ElementAnimation::Scale
                {
                    format!(
                        r"if(lt(t\,{:.6})\,0.75+0.25*(t-{timeline:.6})/{animation_duration:.6}\,1)",
                        timeline + animation_duration
                    )
                } else {
                    String::from("1")
                };
                let exit = if visual.exit_animation == kelios_project::ElementAnimation::Scale {
                    format!(
                        r"if(gt(t\,{:.6})\,0.75+0.25*({end:.6}-t)/{animation_duration:.6}\,1)",
                        end - animation_duration
                    )
                } else {
                    String::from("1")
                };
                animation_filters.push_str(&format!(
                    ",scale=w='iw*({entrance})*({exit})':h='ih*({entrance})*({exit})':eval=frame"
                ));
            }
        }
        let rotation = if is_element && visual.rotation_milli_degrees != 0 {
            format!(
                ",rotate={0:.6}*PI/180:ow=ceil(rotw({0:.6}*PI/180)):oh=ceil(roth({0:.6}*PI/180)):c=none",
                f64::from(visual.rotation_milli_degrees) / 1_000.0
            )
        } else {
            String::new()
        };
        let source = format!("media{sequence}");
        let next = format!("mediaout{sequence}");
        let source_prelude = if asset.kind == AssetKind::Image {
            format!("[{input}:v:0]loop=loop=-1:size=1:start=0,")
        } else {
            format!("[{input}:v:0]")
        };
        graph.push(format!(
            "{source_prelude}trim=start={start:.6}:duration={source_duration:.6},setpts=(PTS-STARTPTS)*{time_scale:.9}+{timeline:.6}/TB,scale={target_width}:-2,format=rgba,crop=w='iw*{crop_width:.6}':h='ih*{crop_height:.6}':x='iw*{crop_x:.6}':y='ih*{crop_y:.6}':exact=1,pad=w='iw/{crop_width:.6}':h='ih/{crop_height:.6}':x='iw/{crop_width:.6}*{crop_x:.6}':y='ih/{crop_height:.6}*{crop_y:.6}':color=black@0.0,colorchannelmixer=aa={opacity:.4}{animation_filters}{rotation}[{source}]"
        ));
        graph.push(format!(
            "[{video_label}][{source}]overlay=x='(main_w-overlay_w)/2+{x_offset:.3}':y='{animated_y}':enable='gte(t,{timeline:.6})*lt(t,{:.6})':format=rgb:eof_action=pass[{next}]",
            timeline + duration
        ));
        video_label = next;
    }
    for (sequence, clip) in project
        .tracks
        .iter()
        .filter(|track| matches!(track.kind,TrackKind::Camera|TrackKind::Media) && !track.muted)
        .flat_map(|track|track.clips.iter().filter(move |clip|track.kind==TrackKind::Camera || clip.visual.composition.is_some()))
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
            ",format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lte(pow(X-W/2,2)+pow(Y-H/2,2),pow(min(W,H)/2,2)),255,0)' "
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
    if super::editor_caption_export::prepare_caption_script(
        project,
        (width, height),
        generated_assets,
    )? {
        graph.push(format!(
            "[{video_label}]ass=filename=captions.ass[captioned]"
        ));
        video_label = String::from("captioned");
    }
    if let Some(background)=ambient_label {
        graph.push(format!("[{background}][{video_label}]overlay=(W-w)/2:(H-h)/2:shortest=1,setsar=1[canvasout]"));
        video_label="canvasout".into();
    } else if (canvas_width, canvas_height) != (width, height)
        || project.output_canvas.padding_percent != 0
    {
        graph.push(format!(
            "[{video_label}]pad={canvas_width}:{canvas_height}:(ow-iw)/2:(oh-ih)/2:color=0x{:06X},setsar=1[canvasout]",
            project.output_canvas.background_rgb
        ));
        video_label = String::from("canvasout");
    }
    let audio_label = append_export_audio(project, assets, &mut inputs, &mut indices, &mut graph)?;
    Ok((
        inputs,
        graph.join(";"),
        format!("[{video_label}]"),
        audio_label,
    ))
}

/// Center transitions on the existing edit boundary. Clone only the adjoining
/// endpoint frames for the overlap, so clip timing, audio and captions do not
/// move and no source frames outside the retained trims are read.
fn transition_overlap(ticks:u64,timebase:f64,fps:f64)->(f64,f64) {
    let frames=(ticks as f64/timebase*fps).round().max(1.0) as u64;
    let before=frames/2;
    (before as f64/fps,(frames-before) as f64/fps)
}

fn append_screen_transitions(screen:&kelios_project::ProjectTrack,timebase:f64,fps:f64,videos:&[String],graph:&mut Vec<String>,output:&str) {
    let mut prepared=Vec::new();
    for (index,clip) in screen.clips.iter().enumerate() {
        let before=index.checked_sub(1).and_then(|previous|screen.clips[previous].transition_out)
            .map_or(0.0,|transition|transition_overlap(transition.duration_ticks,timebase,fps).0);
        let after=clip.transition_out.map_or(0.0,|transition|transition_overlap(transition.duration_ticks,timebase,fps).1);
        let label=format!("transitionclip{index}");
        graph.push(format!("{}format=gbrp,tpad=start_mode=clone:start_duration={before:.9}:stop_mode=clone:stop_duration={after:.9},settb=AVTB,setpts=PTS-STARTPTS[{label}]",videos[index]));
        prepared.push(label);
    }
    let mut current=prepared[0].clone();
    let mut boundary=screen.clips[0].duration_ticks as f64/timebase;
    for index in 1..prepared.len() {
        let next=format!("transitionjoin{index}");
        if let Some(transition)=screen.clips[index-1].transition_out {
            // Integral frame padding and overlap prevent cumulative duration
            // drift for odd-frame and sub-frame transition requests.
            let (before,after)=transition_overlap(transition.duration_ticks,timebase,fps);
            let duration=before+after;
            let expression=super::editor_transition_effects::expression(transition.kind);
            graph.push(format!("[{current}][{}]xfade=transition=custom:expr='{expression}':duration={duration:.9}:offset={:.9}[{next}]",prepared[index],boundary-before));
        } else {
            graph.push(format!("[{current}][{}]concat=n=2:v=1:a=0[{next}]",prepared[index]));
        }
        boundary+=screen.clips[index].duration_ticks as f64/timebase;
        current=next;
    }
    graph.push(format!("[{current}]format=yuv420p[{output}]"));
}

// Shared by rendered exports and video stream-copy exports. Audio edits,
// sidecars, gain, fades, mute, channel layout and timeline mixing stay identical.
pub(super) fn append_export_audio(
    project: &ProjectManifest,
    assets: &HashMap<String, PathBuf>,
    inputs: &mut Vec<PathBuf>,
    indices: &mut HashMap<String, usize>,
    graph: &mut Vec<String>,
) -> Result<Option<String>> {
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut audio = Vec::new();
    let mut audio_layouts = HashMap::new();
    for (sequence, (track, clip, asset)) in project.audio_clips().into_iter().enumerate() {
        if track.muted || clip.audio.muted {
            continue;
        }
        let input = input_for(&asset.id, assets, inputs, indices)?;
        let source_path = assets
            .get(&asset.id)
            .context("audio source is unavailable")?;
        let mono = *audio_layouts
            .entry(source_path.clone())
            .or_insert_with(|| probe_media(source_path).is_ok_and(|probe| probe.audio_mono));
        let layout = if mono {
            ",pan=stereo|c0=c0|c1=c0"
        } else {
            ",aformat=channel_layouts=stereo"
        };
        let start = clip.source_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let source_duration = clip.source_duration_ticks() as f64 / timebase;
        let tempo = atempo_filters(source_duration / duration);
        let delay = clip.timeline_start_ticks.saturating_mul(1_000)
            / project.timebase.ticks_per_second.max(1) as u64;
        let gain = f64::from(clip.audio.gain_milli) / 1_000.0;
        let fade_in = clip.audio.fade_in_ticks as f64 / timebase;
        let fade_out = clip.audio.fade_out_ticks as f64 / timebase;
        let mut fades = String::new();
        if fade_in > 0.0 {
            fades.push_str(&format!(",afade=t=in:st=0:d={fade_in:.6}"));
        }
        if fade_out > 0.0 {
            fades.push_str(&format!(
                ",afade=t=out:st={:.6}:d={fade_out:.6}",
                (duration - fade_out).max(0.0)
            ));
        }
        let label = format!("audio{sequence}");
        // atempo changes sample counts. Rebuild timestamps from output sample
        // positions before fades/delay and again after padding, so compressed
        // input timestamps cannot cause the final trim to discard real sound.
        graph.push(format!("[{input}:a:0]atrim=start={start:.6}:duration={source_duration:.6},asetpts=PTS-STARTPTS{tempo},asetpts=N/SR/TB{layout},volume={gain:.4}{fades},adelay={delay}:all=1,asetpts=N/SR/TB[{label}]"));
        audio.push(format!("[{label}]"));
    }
    let audio_label = (!audio.is_empty()).then(|| {
        graph.push(format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,atrim=duration={:.6}[audioout]",
            audio.join(""),
            audio.len(),
            project.duration_seconds()
        ));
        String::from("[audioout]")
    });
    Ok(audio_label)
}

fn auto_zoom_expressions(
    plan: &kelios_project::AutoZoomPlan,
    fps: f64,
) -> (String, String, String, String, String) {
    let time = format!("(on/{:.9})", fps.max(1.0));
    let (zoom, focus_x, focus_y) = auto_zoom_state_expressions(plan, &time);
    let x = format!(r"iw*({focus_x})*(1-1/zoom)");
    let y = format!(r"ih*({focus_y})*(1-1/zoom)");
    (zoom, x, y, focus_x, focus_y)
}

fn auto_zoom_state_expressions(
    plan: &kelios_project::AutoZoomPlan,
    time: &str,
) -> (String, String, String) {
    auto_zoom_state_expressions_in_window(plan, time, None)
}

fn auto_zoom_state_expressions_in_window(
    plan: &kelios_project::AutoZoomPlan,
    time: &str,
    window: Option<(u64, u64)>,
) -> (String, String, String) {
    let mut zoom = String::from("1");
    let mut focus_x = String::from("0.5");
    let mut focus_y = String::from("0.5");
    for segment in plan.segments.iter().rev().filter(|segment| {
        window.is_none_or(|(start, end)| segment.start_ticks <= end && segment.end_ticks >= start)
    }) {
        let start = ticks_seconds(segment.start_ticks);
        let enter_until = ticks_seconds(segment.enter_until_ticks);
        let hold = ticks_seconds(segment.hold_until_ticks);
        let end = ticks_seconds(segment.end_ticks);
        let enter = normalized_expression(time, start, enter_until);
        let exit = normalized_expression(time, hold, end);
        let enter_eased = motion_easing_expression(&enter, plan.settings.motion);
        let exit_eased = format!(
            "1-({})",
            motion_easing_expression(&exit, plan.settings.motion)
        );
        let eased = format!(
            r"if(lt({time}\,{enter_until:.9})\,{enter_eased}\,if(gt({time}\,{hold:.9})\,{exit_eased}\,1))"
        );
        let target = f64::from(segment.scale_milli) / 1_000.0;
        let mut segment_x = auto_zoom_focus_expression(
            &segment.focus,
            time,
            true,
            plan.settings.motion,
            segment
                .focus_glide_ticks
                .unwrap_or_else(|| plan.settings.motion.focus_glide_ticks()),
        );
        let mut segment_y = auto_zoom_focus_expression(
            &segment.focus,
            time,
            false,
            plan.settings.motion,
            segment
                .focus_glide_ticks
                .unwrap_or_else(|| plan.settings.motion.focus_glide_ticks()),
        );
        if segment.framing.is_empty() {
            zoom = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,1+{:.6}*({eased})\,{zoom})", target - 1.0);
        } else {
            let (scale, x, y) = auto_zoom_framing_expressions(&segment.framing, time, plan.settings.motion);
            segment_x = x; segment_y = y;
            zoom = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,1+(({scale})-1)*({eased})\,{zoom})");
        }
        focus_x = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,{segment_x}\,{focus_x})");
        focus_y = format!(r"if(between({time}\,{start:.9}\,{end:.9})\,{segment_y}\,{focus_y})");
    }
    (zoom, focus_x, focus_y)
}

fn append_pointer_overlays(
    project: &ProjectManifest,
    interactions: &[kelios_project::InteractionEvent],
    auto_zoom: Option<&kelios_project::AutoZoomPlan>,
    recording_ranges: &[(u64, u64)],
    fps: f64,
    pixel_scale: f64,
    generated_assets: &Path,
    inputs: &mut Vec<PathBuf>,
    graph: &mut Vec<String>,
    video_label: &mut String,
) -> Result<()> {
    let cursor_events = interactions
        .iter()
        .filter(|event| event.kind == kelios_project::InteractionKind::CursorMove)
        .collect::<Vec<_>>();
    let time = String::from("t");
    // Click feedback is generated at export resolution after the screen zoom,
    // so its circular edge never passes through the screen resampler.
    let visible = recording_ranges_expression(recording_ranges, "t", 1.0);
    for (sequence, click) in interactions
        .iter()
        .filter(|event| event.kind == kelios_project::InteractionKind::Click)
        .enumerate()
    {
        let start = ticks_seconds(click.at_ticks);
        let end = (start + 0.45).min(project.duration_seconds());
        if end <= start {
            continue;
        }
        let (zoom, focus_x, focus_y) = auto_zoom
            .map(|plan| {
                auto_zoom_state_expressions_in_window(
                    plan,
                    &time,
                    Some((
                        click.at_ticks,
                        click
                            .at_ticks
                            .saturating_add(450_000)
                            .min(project.duration_ticks),
                    )),
                )
            })
            .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
        let source = format!("ripple-source-{sequence}");
        let next = format!("pointer-ripple-{sequence}");
        let progress = format!("N/{:.6}", fps.max(1.0) * 0.45);
        let eased = format!(r"1-pow(1-({progress})\,3)");
        let radius = format!("10+34*({eased})");
        let distance = format!(r"abs(hypot(X-48\,Y-48)-({radius}))");
        let alpha = format!(r"230*(1-({progress}))*max(0\,min(1\,3.25-({distance})))");
        graph.push(format!(
            r"color=c=black@0.0:s=96x96:r={fps:.6}:d=0.45,format=rgba,geq=r='if(lte({distance}\,1.75)\,255\,10)':g='if(lte({distance}\,1.75)\,255\,10)':b='if(lte({distance}\,1.75)\,255\,10)':a='{alpha}',scale=w='max(2,96*{pixel_scale:.9})':h='max(2,96*{pixel_scale:.9})',setpts=PTS+{start:.9}/TB[{source}]"
        ));
        let raw_x = f64::from(click.x) / 10_000.0;
        let raw_y = f64::from(click.y) / 10_000.0;
        let mapped_x = format!("({focus_x})+({raw_x:.6}-({focus_x}))*({zoom})");
        let mapped_y = format!("({focus_y})+({raw_y:.6}-({focus_y}))*({zoom})");
        graph.push(format!(
            r"[{video_label}][{source}]overlay=x='main_w*({mapped_x})-overlay_w/2':y='main_h*({mapped_y})-overlay_h/2':enable='between(t\,{start:.9}\,{end:.9})*({visible})':eof_action=pass[{next}]"
        ));
        *video_label = next;
    }

    if project.baked_cursor {
        return Ok(());
    }

    let cursor_assets = super::editor_pointer_export::prepare_cursor_assets(
        generated_assets,
        cursor_events.iter().map(|event| event.cursor),
    )?;
    let cursor_size = 32.0 * kelios_project::cursor_size_scale(project.cursor_size_percent);
    for (sequence, appearance) in [
        kelios_project::CursorAppearance::Arrow,
        kelios_project::CursorAppearance::Hand,
        kelios_project::CursorAppearance::Grabbing,
        kelios_project::CursorAppearance::Pencil,
        kelios_project::CursorAppearance::IBeam,
    ]
    .into_iter()
    .enumerate()
    {
        let Some(path) = cursor_assets.get(&appearance) else {
            continue;
        };
        let chunks = cursor_chunks(
            &cursor_events,
            appearance,
            project.duration_ticks,
            recording_ranges,
        );
        if chunks.is_empty() {
            continue;
        }
        let input = inputs.len();
        inputs.push(path.clone());
        let cursor_source = format!("pointer-cursor-source-{sequence}");
        let (cursor_zoom, _, _) = auto_zoom
            .map(|plan| auto_zoom_state_expressions(plan, &time))
            .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
        graph.push(format!(
            "[{input}:v:0]format=rgba,loop=loop=-1:size=1:start=0,setpts=N/{fps:.6}/TB,scale=w='max(2,{cursor_size}*{pixel_scale:.9}*({cursor_zoom}))':h='max(2,{cursor_size}*{pixel_scale:.9}*({cursor_zoom}))':eval=frame[{cursor_source}]"
        ));
        let cursor_labels = if chunks.len() == 1 {
            vec![cursor_source]
        } else {
            let labels = (0..chunks.len())
                .map(|chunk| format!("pointer-cursor-source-{sequence}-{chunk}"))
                .collect::<Vec<_>>();
            graph.push(format!(
                "[{}]split={}{}",
                cursor_source,
                labels.len(),
                labels
                    .iter()
                    .map(|label| format!("[{label}]"))
                    .collect::<String>()
            ));
            labels
        };
        let (hotspot_x, hotspot_y) = cursor_hotspot(appearance);
        let hotspot_x = f64::from(hotspot_x) / 32.0;
        let hotspot_y = f64::from(hotspot_y) / 32.0;
        for (chunk_sequence, (chunk, cursor)) in chunks.into_iter().zip(cursor_labels).enumerate() {
            let (zoom, focus_x, focus_y) = auto_zoom
                .map(|plan| {
                    auto_zoom_state_expressions_in_window(
                        plan,
                        &time,
                        Some((
                            cursor_events[chunk.start].at_ticks,
                            if chunk.point_end == cursor_events.len() {
                                project.duration_ticks
                            } else {
                                cursor_events[chunk.point_end - 1].at_ticks
                            },
                        )),
                    )
                })
                .unwrap_or_else(|| (String::from("1"), String::from("0.5"), String::from("0.5")));
            let cursor_points = cursor_events[chunk.start..chunk.point_end]
                .iter()
                .map(|event| kelios_project::AutoZoomFocusPoint {
                    at_ticks: event.at_ticks,
                    x: event.x,
                    y: event.y,
                })
                .collect::<Vec<_>>();
            let cursor_x = focus_expression(&cursor_points, &time, true);
            let cursor_y = focus_expression(&cursor_points, &time, false);
            let mapped_x = format!("({focus_x})+(({cursor_x})-({focus_x}))*({zoom})");
            let mapped_y = format!("({focus_y})+(({cursor_y})-({focus_y}))*({zoom})");
            let next = format!("pointer-cursor-{sequence}-{chunk_sequence}");
            graph.push(format!(
                "[{video_label}][{cursor}]overlay=x='main_w*({mapped_x})-overlay_w*{hotspot_x:.6}':y='main_h*({mapped_y})-overlay_h*{hotspot_y:.6}':enable='{}':eof_action=pass[{next}]",
                chunk.intervals.join("+")
            ));
            *video_label = next;
        }
    }
    Ok(())
}

const MAX_CURSOR_EVENTS_PER_EXPRESSION: usize = 24;

struct CursorChunk {
    start: usize,
    point_end: usize,
    intervals: Vec<String>,
}

fn cursor_chunks(
    events: &[&kelios_project::InteractionEvent],
    appearance: kelios_project::CursorAppearance,
    duration_ticks: u64,
    recording_ranges: &[(u64, u64)],
) -> Vec<CursorChunk> {
    (0..events.len())
        .step_by(MAX_CURSOR_EVENTS_PER_EXPRESSION)
        .filter_map(|start| {
            let end = (start + MAX_CURSOR_EVENTS_PER_EXPRESSION).min(events.len());
            let intervals = events[start..end]
                .iter()
                .enumerate()
                .filter(|(_, event)| event.cursor == appearance)
                .flat_map(|(offset, event)| {
                    let index = start + offset;
                    let interval_end = events
                        .get(index + 1)
                        .map_or(duration_ticks, |next| next.at_ticks)
                        .max(event.at_ticks);
                    recording_ranges
                        .iter()
                        .filter_map(move |(range_start, range_end)| {
                            let visible_start = event.at_ticks.max(*range_start);
                            let visible_end = interval_end.min(*range_end);
                            (visible_end > visible_start).then(|| {
                                format!(
                                    "gte(t\\,{:.9})*lt(t\\,{:.9})",
                                    ticks_seconds(visible_start),
                                    ticks_seconds(visible_end)
                                )
                            })
                        })
                })
                .collect::<Vec<_>>();
            (!intervals.is_empty()).then_some(CursorChunk {
                start,
                // One look-ahead point keeps interpolation continuous at the
                // boundary while bounding each FFmpeg expression's depth.
                point_end: (end + 1).min(events.len()),
                intervals,
            })
        })
        .collect()
}

fn recording_ranges_expression(ranges: &[(u64, u64)], time: &str, time_scale: f64) -> String {
    if ranges.is_empty() {
        return String::from("0");
    }
    ranges
        .iter()
        .map(|(start, end)| {
            let start = ticks_seconds(*start) * time_scale;
            let end = ticks_seconds(*end) * time_scale;
            format!("gte({time}\\,{start:.9})*lt({time}\\,{end:.9})")
        })
        .collect::<Vec<_>>()
        .join("+")
}

fn cursor_hotspot(appearance: kelios_project::CursorAppearance) -> (u8, u8) {
    match appearance {
        kelios_project::CursorAppearance::Arrow => (5, 5),
        kelios_project::CursorAppearance::Hand => (11, 3),
        kelios_project::CursorAppearance::Grabbing => (16, 16),
        kelios_project::CursorAppearance::Pencil => (3, 29),
        kelios_project::CursorAppearance::IBeam => (16, 16),
        kelios_project::CursorAppearance::Hidden => (0, 0),
    }
}

fn normalized_expression(time: &str, start: f64, end: f64) -> String {
    if end <= start {
        return String::from("1");
    }
    format!(r"max(0\,min(1\,({time}-{start:.9})/{:.9}))", end - start)
}

fn motion_easing_expression(progress: &str, motion: kelios_project::AutoZoomMotion) -> String {
    match motion {
        kelios_project::AutoZoomMotion::Smooth => {
            format!("({progress})*({progress})*(3-2*({progress}))")
        }
        kelios_project::AutoZoomMotion::Responsive => {
            let omega = 9.0_f64;
            let end = 1.0 - (1.0 + omega) * (-omega).exp();
            format!("(1-(1+{omega:.3}*({progress}))*exp(-{omega:.3}*({progress})))/{end:.9}")
        }
    }
}

fn focus_expression(
    points: &[kelios_project::AutoZoomFocusPoint],
    time: &str,
    horizontal: bool,
) -> String {
    let Some(first) = points.first() else {
        return String::from("0.5");
    };
    let coordinate = |point: &kelios_project::AutoZoomFocusPoint| {
        f64::from(if horizontal { point.x } else { point.y }) / 10_000.0
    };
    let mut expression = format!("{:.6}", coordinate(points.last().unwrap_or(first)));
    for pair in points.windows(2).rev() {
        let left = pair[0];
        let right = pair[1];
        let start = ticks_seconds(left.at_ticks);
        let end = ticks_seconds(right.at_ticks);
        let left_value = coordinate(&left);
        let interpolation = if right.at_ticks.saturating_sub(left.at_ticks)
            <= kelios_project::MAX_CURSOR_INTERPOLATION_TICKS
        {
            let progress = normalized_expression(time, start, end);
            let delta = coordinate(&right) - left_value;
            format!("{left_value:.6}+{delta:.6}*({progress})")
        } else {
            format!("{left_value:.6}")
        };
        expression = format!(r"if(lt({time}\,{end:.9})\,{interpolation}\,{expression})");
    }
    format!(
        r"if(lt({time}\,{:.9})\,{:.6}\,{expression})",
        ticks_seconds(first.at_ticks),
        coordinate(first)
    )
}

fn auto_zoom_focus_expression(
    points: &[kelios_project::AutoZoomFocusPoint],
    time: &str,
    horizontal: bool,
    motion: kelios_project::AutoZoomMotion,
    glide_ticks: u64,
) -> String {
    let Some(first) = points.first() else {
        return String::from("0.5");
    };
    let coordinate = |point: &kelios_project::AutoZoomFocusPoint| {
        f64::from(if horizontal { point.x } else { point.y }) / 10_000.0
    };
    let mut expression = format!("{:.6}", coordinate(first));
    for transition in kelios_project::auto_zoom_focus_transitions(points, motion, glide_ticks).skip(1) {
        let start = ticks_seconds(transition.start_ticks);
        let progress = normalized_expression(time, start, start + ticks_seconds(transition.duration_ticks));
        let eased = motion_easing_expression(&progress, motion);
        let left_value = if horizontal { transition.from_x } else { transition.from_y };
        let delta = if horizontal { transition.to_x } else { transition.to_y } - left_value;
        let interpolation = format!("{left_value:.12}+{delta:.12}*({eased})");
        expression = format!(r"if(lt({time}\,{start:.9})\,{expression}\,{interpolation})");
    }
    expression
}

fn auto_zoom_framing_expressions(points: &[kelios_project::AutoZoomFramingPoint], time: &str,
    motion: kelios_project::AutoZoomMotion) -> (String, String, String) {
    let mut values = [Vec::new(), Vec::new(), Vec::new()];
    let mut transitions = kelios_project::auto_zoom_framing_transitions(points, motion).peekable();
    let mut first = true;
    while let Some(transition) = transitions.next() {
        let start = ticks_seconds(transition.start_ticks);
        let end = ticks_seconds(transition.start_ticks.saturating_add(transition.duration_ticks));
        let progress = motion_easing_expression(&normalized_expression(time, start, end), motion);
        let condition = match transitions.peek() {
            Some(next) if first => format!(r"lt({time}\,{:.9})", ticks_seconds(next.start_ticks)),
            Some(next) => format!(r"gte({time}\,{start:.9})*lt({time}\,{:.9})", ticks_seconds(next.start_ticks)),
            None if first => "1".into(),
            None => format!(r"gte({time}\,{start:.9})"),
        };
        let from = [transition.from.scale, transition.from.focus_x, transition.from.focus_y];
        let to = [transition.to.scale, transition.to.focus_x, transition.to.focus_y];
        for axis in 0..3 {
            values[axis].push(format!(r"if({condition}\,{:.12}+{:.12}*({progress})\,0)", from[axis], to[axis] - from[axis]));
        }
        first = false;
    }
    // Balanced sums avoid deeply nested conditional expressions on long drags.
    fn balanced_sum(terms: &[String]) -> String {
        match terms.len() { 0 => "0".into(), 1 => terms[0].clone(), count => {
            let mid = count / 2; format!("({})+({})", balanced_sum(&terms[..mid]), balanced_sum(&terms[mid..]))
        }}
    }
    (balanced_sum(&values[0]), balanced_sum(&values[1]), balanced_sum(&values[2]))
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
