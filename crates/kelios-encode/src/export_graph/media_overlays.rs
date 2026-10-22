use super::*;

pub(super) fn append_media_overlays(
    project: &ProjectManifest,
    assets: &HashMap<String, PathBuf>,
    size: (u32, u32),
    timebase: f64,
    inputs: &mut Vec<PathBuf>,
    indices: &mut HashMap<String, usize>,
    graph: &mut Vec<String>,
    video_label: &mut String,
) -> Result<()> {
    let (width, height) = size;
    for (sequence, clip) in project
        .tracks
        .iter()
        .filter(|track| {
            matches!(track.kind, TrackKind::Media | TrackKind::Stickers) && !track.muted
        })
        .flat_map(|track| {
            track.clips.iter().filter(move |clip| {
                track.kind != TrackKind::Media || clip.visual.composition.is_none()
            })
        })
        .enumerate()
    {
        if clip.visual.region_blur.is_some() {continue;}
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
        let input = input_for(&clip.asset_id, assets, inputs, indices)?;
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
        *video_label = next;
    }
    Ok(())
}
