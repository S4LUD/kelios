use super::*;

// Timeline bounds, with source and neighboring-clip limits. Retimed clips can
// be shortened here; extending their source span is not supported by Trim*.
fn audio_trim_bounds(project:&ProjectManifest,clip:&TimelineClip)->(u64,u64,u64) {
    let end=clip.timeline_start_ticks.saturating_add(clip.duration_ticks);
    let minimum=(u64::from(project.timebase.ticks_per_second)/100).max(1).min(clip.duration_ticks);
    let extend=clip.speed_milli==1000 && clip.source_duration_ticks()==clip.duration_ticks;
    let mut start=if extend {clip.timeline_start_ticks.saturating_sub(clip.source_start_ticks)}else{clip.timeline_start_ticks};
    let remaining=project.assets.iter().find(|asset|asset.id==clip.asset_id)
        .map_or(0,|asset|asset.duration_ticks.saturating_sub(clip.source_start_ticks.saturating_add(clip.source_duration_ticks())));
    let mut maximum=if extend {end.saturating_add(remaining)}else{end};
    if let Some(track)=project.tracks.iter().find(|track|track.clips.iter().any(|other|other.id==clip.id)) {
        for other in track.clips.iter().filter(|other|other.id!=clip.id) {
            let other_end=other.timeline_start_ticks.saturating_add(other.duration_ticks);
            if other_end<=clip.timeline_start_ticks {start=start.max(other_end);}
            if other.timeline_start_ticks>=end {maximum=maximum.min(other.timeline_start_ticks);}
        }
    }
    (start,maximum,minimum)
}

#[component]
pub(crate) fn AudioClipControls(
    clip: TimelineClip,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let clip_id = clip.id.clone();
    let controls_saving = busy() || editor_commands::editor_edits_pending();
    let trim_id = clip.id.clone();
    let can_trim = session.read().as_ref().is_some_and(|active| {
        active
            .project
            .audio_duration_trimmed_to_video(&clip.id)
            .is_ok_and(|duration| duration < clip.duration_ticks)
    });
    let gain = clip.audio.gain_milli;
    let fade_in_ms = clip.audio.fade_in_ticks / 1_000;
    let fade_out_ms = clip.audio.fade_out_ticks / 1_000;
    let duration_ms = clip.duration_ticks / 1_000;
    let fade_in_clip_id = clip.id.clone();
    let fade_out_clip_id = clip.id.clone();
    let mute_id = clip.id.clone();
    let muted = clip.audio.muted;
    let start_id=clip.id.clone();let end_id=clip.id.clone();let export_id=clip.id.clone();
    let start=clip.timeline_start_ticks;let end=start.saturating_add(clip.duration_ticks);
    let (minimum_start,maximum_end,minimum_duration,ticks)=session.read().as_ref().map(|active|{
        let (first,last,minimum)=audio_trim_bounds(&active.project,&clip);
        (first,last,minimum,active.project.timebase.ticks_per_second)
    }).unwrap_or((start,end,1,1_000_000));
    let clock=f64::from(ticks.max(1))/1000.0;
    let maximum_start=end.saturating_sub(minimum_duration);
    let minimum_end=start.saturating_add(minimum_duration);
    let can_export=session.read().as_ref().is_some_and(|active|narration_creator::can_export_voice(&active.project,&clip.id));
    rsx! { section { class: "editor-audio-controls",
        SettingsValueSlider {label:"Trim start",aria_label:"Audio clip start on timeline",min:minimum_start as f64/clock,max:maximum_start as f64/clock,step:1.0,value:start as f64/clock,disabled:controls_saving,format:SliderValueFormat::SecondsMillis,
            oncommit:move |value:f64| {
                if !value.is_finite(){return;}
                let target=((value*clock).round() as u64).clamp(minimum_start,maximum_start);
                let delta=target as i128-start as i128;
                if delta!=0 {if let Ok(delta_ticks)=i64::try_from(delta){submit_editor_edit(EditOperation::TrimStart{clip_id:start_id.clone(),delta_ticks},session,busy,error,can_undo,can_redo);}}
            }
        }
        SettingsValueSlider {label:"Trim end",aria_label:"Audio clip end on timeline",min:minimum_end as f64/clock,max:maximum_end as f64/clock,step:1.0,value:end as f64/clock,disabled:controls_saving,format:SliderValueFormat::SecondsMillis,
            oncommit:move |value:f64| {
                if !value.is_finite(){return;}
                let target=((value*clock).round() as u64).clamp(minimum_end,maximum_end);
                let delta=end as i128-target as i128;
                if delta!=0 {if let Ok(delta_ticks)=i64::try_from(delta){submit_editor_edit(EditOperation::TrimEnd{clip_id:end_id.clone(),delta_ticks},session,busy,error,can_undo,can_redo);}}
            }
        }
        label {class:"audio-clip-mute-row",
            span {"Mute clip"}
            input {r#type:"checkbox",checked:muted,disabled:busy(),
                onchange:move |event|submit_editor_edit(EditOperation::SetAudio{clip_id:mute_id.clone(),gain_milli:gain,muted:event.checked()},session,busy,error,can_undo,can_redo),
            }
        }
            SettingsValueSlider {label:"Volume", aria_label: "Selected audio volume", min: 0.0, max: 2000.0, step: 10.0, value: f64::from(gain), disabled: controls_saving,format:SliderValueFormat::PercentMilli,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::SetAudio {
                    clip_id: clip_id.clone(), gain_milli: value.round() as u16, muted,
                }, session, busy, error, can_undo, can_redo),
            }
            SettingsValueSlider {label:"Fade in", aria_label: "Fade in", min: 0.0, max: duration_ms.saturating_sub(fade_out_ms) as f64, step: 100.0, value: fade_in_ms as f64, disabled: controls_saving,format:SliderValueFormat::SecondsMillis,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                    clip_id: fade_in_clip_id.clone(), fade_in_ticks: Some(value.round() as u64 * 1_000), fade_out_ticks: None,
                }, session, busy, error, can_undo, can_redo),
            }
            SettingsValueSlider {label:"Fade out", aria_label: "Fade out", min: 0.0, max: duration_ms.saturating_sub(fade_in_ms) as f64, step: 100.0, value: fade_out_ms as f64, disabled: controls_saving,format:SliderValueFormat::SecondsMillis,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                    clip_id: fade_out_clip_id.clone(), fade_in_ticks: None, fade_out_ticks: Some(value.round() as u64 * 1_000),
                }, session, busy, error, can_undo, can_redo),
            }
        div {class:"audio-clip-trim-action",
            button { disabled:busy() || !can_trim,
                title:if can_trim {"Shorten this audio clip to the main video's end"}else{"Available when this audio clip crosses the main video's end"},
                onclick:move |_|submit_editor_edit(EditOperation::TrimAudioToVideoEnd {clip_id:trim_id.clone()},session,busy,error,can_undo,can_redo),
                Scissors {size:15,stroke_width:2}
                "Trim to video end"
            }
            if can_export {button {disabled:controls_saving,onclick:move |_|narration_creator::export_voice_clip(export_id.clone(),session,error),
                lucide_dioxus::Download {size:15} "Export audio…"
            }}
        }
    } }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imported_audio_trim_bounds_respect_source_neighbors_and_speed() {
        let mut project=ProjectManifest::new("trim",10.0,30);
        project.assets.push(kelios_project::ProjectAsset{id:"music".into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:"music.mp3".into(),duration_ticks:10_000_000,waveform:None});
        project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"music".into(),timeline_start_ticks:2_000_000,as_element:false}).unwrap();
        let track=project.tracks.iter_mut().find(|track|track.kind==TrackKind::Audio).unwrap();
        let mut clip=track.clips[0].clone();
        clip.source_start_ticks=2_000_000;clip.source_duration_ticks=Some(4_000_000);clip.duration_ticks=4_000_000;
        track.clips[0]=clip.clone();
        assert_eq!(audio_trim_bounds(&project,&clip),(0,10_000_000,10_000));
        let mut previous=clip.clone();previous.id="before".into();previous.timeline_start_ticks=0;previous.duration_ticks=1_000_000;
        let mut next=clip.clone();next.id="after".into();next.timeline_start_ticks=7_000_000;
        project.tracks.iter_mut().find(|track|track.kind==TrackKind::Audio).unwrap().clips.extend([previous,next]);
        assert_eq!(audio_trim_bounds(&project,&clip),(1_000_000,7_000_000,10_000));
        clip.speed_milli=2000;clip.duration_ticks=2_000_000;
        assert_eq!(audio_trim_bounds(&project,&clip),(2_000_000,4_000_000,10_000));
    }
}
