use super::*;
use editor_timeline_support::{TimelineTimeMap,timeline_cut_classes};

/// Project the pending gesture through the audio's source clock. This must
/// match committed trim semantics; moving a clip never changes its source.
fn preview_clip(clip:&kelios_project::TimelineClip,start:u64,duration:u64)->kelios_project::TimelineClip {
    let mut preview=clip.clone();
    if duration!=clip.duration_ticks {
        if start!=clip.timeline_start_ticks {
            if start>clip.timeline_start_ticks {
                let removed=clip.source_offset_at(start-clip.timeline_start_ticks);
                preview.source_start_ticks=clip.source_start_ticks.saturating_add(removed);
                preview.source_duration_ticks=Some(clip.source_duration_ticks().saturating_sub(removed));
            }else{
                let added=clip.timeline_start_ticks-start;
                preview.source_start_ticks=clip.source_start_ticks.saturating_sub(added);
                preview.source_duration_ticks=Some(clip.source_duration_ticks().saturating_add(added));
            }
        }else{
            preview.source_duration_ticks=Some(if duration<clip.duration_ticks {clip.source_offset_at(duration)}
                else{clip.source_duration_ticks().saturating_add(duration-clip.duration_ticks)});
        }
    }
    preview.timeline_start_ticks=start;preview.duration_ticks=duration;preview
}

#[component]
pub(super) fn GuideToggle(clip_id:String,on_close:EventHandler<()>)->Element {
    let Some(mut selection)=try_consume_context::<timeline_selection::TimelineSelection>() else{return rsx!{};};
    if !timeline_selection::has_sentence_guides(&clip_id){return rsx!{};}
    let expanded=(selection.sentence_guides_expanded)();
    rsx! {button {r#type:"button",class:"dropdown-option",role:"menuitem",
        onclick:move |_|{selection.sentence_guides_expanded.set(!expanded);on_close.call(());},
        lucide_dioxus::TextQuote {size:15}
        if expanded {"Collapse sentence guides"}else{"Expand sentence guides"}
    }}
}

pub(super) fn render_guides(project:&ProjectManifest,track:&kelios_project::ProjectTrack,map:&TimelineTimeMap,
    drag:Option<&TimelineClipDrag>,positions:&std::collections::HashMap<String,u64>,
    mut playing:Signal<bool>,mut playhead:Signal<f64>,trim_edge:Option<u64>)->Element {
    let mut selection=try_consume_context::<timeline_selection::TimelineSelection>();
    let expanded=selection.is_none_or(|selection|(selection.sentence_guides_expanded)());
    if !track.clips.iter().any(|clip|project.narration_guides.get(&clip.asset_id).is_some_and(|cues|!cues.is_empty())) {return rsx!{};}
    let ticks=f64::from(project.timebase.ticks_per_second.max(1));
    let mut cues=Vec::new();
    for clip in &track.clips {
        let direct=drag.filter(|drag|drag.clip_id==clip.id);
        let start=positions.get(&clip.id).copied().or_else(||direct.map(|drag|drag.proposed_start_ticks)).unwrap_or(clip.timeline_start_ticks);
        let duration=direct.map_or(clip.duration_ticks,|drag|drag.proposed_duration_ticks);
        let (start,duration)=timeline_selection::preview(&clip.id).unwrap_or((start,duration));
        let preview=preview_clip(clip,start,duration);
        for (index,cue) in project.story_cues_for_clip(&preview).into_iter().enumerate(){cues.push((clip.id.clone(),index,cue));}
    }
    let boundaries=cues.iter().map(|(_,_,cue)|(cue.start_ticks,cue.end_ticks)).collect::<Vec<_>>();
    rsx! {div {class:if expanded {"timeline-track-row timeline-recorded-audio-row timeline-story-guide-row"}else{"timeline-track-row timeline-recorded-audio-row timeline-story-guide-row collapsed"},
        button {r#type:"button",class:"timeline-track-label timeline-guide-toggle",aria_expanded:expanded,
            aria_label:if expanded {"Collapse sentence guides"}else{"Expand sentence guides"},
            title:if expanded {"Collapse sentence guides"}else{"Expand sentence guides"},
            onclick:move |event|{event.stop_propagation();if let Some(ref mut selection)=selection {selection.sentence_guides_expanded.set(!expanded);}},
            if expanded {lucide_dioxus::TextQuote {size:15}}else{lucide_dioxus::ChevronRight {size:10}}
        }
        div {class:"timeline-lane",aria_label:"Narration sentence guides",
            span {class:"timeline-playhead-segment",aria_hidden:"true"}
            if let Some(edge)=trim_edge {span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",map.percent(edge).clamp(0.0,100.0)),aria_hidden:"true"}}
            if let Some(target)=timeline_selection::snap_target() {span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",map.percent(target)),aria_hidden:"true"}}
            for (clip_id,index,cue) in cues {
                button {r#type:"button",class:format!("{}{}",if playhead()>=cue.start_ticks as f64/ticks && playhead()<cue.end_ticks as f64/ticks {"timeline-clip timeline-story-cue active"}else{"timeline-clip timeline-story-cue"},timeline_cut_classes(boundaries.iter().any(|(_,end)|*end==cue.start_ticks),boundaries.iter().any(|(start,_)|*start==cue.end_ticks))),
                    key:"{clip_id}-cue-{index}",
                    style:format!("left:{:.8}%;width:{:.8}%;",map.percent(cue.start_ticks),(map.percent(cue.end_ticks)-map.percent(cue.start_ticks)).max(0.0)),
                    title:format!("{}–{} · Click to seek · {}",fmt_timeline_time(cue.start_ticks as f64/ticks,true),fmt_timeline_time(cue.end_ticks as f64/ticks,true),cue.text),
                    aria_label:format!("Sentence {}: {}",index+1,cue.text),
                    "data-cue-start":cue.start_ticks.to_string(),"data-cue-end":cue.end_ticks.to_string(),
                    "data-audio-clip":clip_id,
                    onpointerdown:move |event|event.stop_propagation(),
                    onclick:move |event|{event.stop_propagation();playing.set(false);let seconds=cue.start_ticks as f64/ticks;playhead.set(seconds);if let Some(media)=editor_preview_media(){let _=media.pause();}seek_editor_media_to_timeline(seconds,false);},
                    span {"{index+1}. {cue.text}"}
                }
            }
        }
        div {class:"timeline-add-spacer"}
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture()->(ProjectManifest,String) {
        let mut project=ProjectManifest::new("guide-preview",10.0,30);
        project.assets.push(kelios_project::ProjectAsset{id:"voice".into(),kind:AssetKind::Audio,display_name:None,
            is_element:false,generated:true,relative_path:"voice.wav".into(),duration_ticks:6_000_000,waveform:None});
        project.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"voice".into(),timeline_start_ticks:1_000_000,as_element:false}).unwrap();
        let clip=project.tracks.iter_mut().flat_map(|track|&mut track.clips).find(|clip|clip.asset_id=="voice").unwrap();
        clip.source_start_ticks=500_000;clip.source_duration_ticks=Some(4_000_000);clip.duration_ticks=2_000_000;clip.speed_milli=2000;
        let id=clip.id.clone();
        project.narration_guides.insert("voice".into(),vec![kelios_project::StoryCue{text:"First.".into(),start_ticks:500_000,end_ticks:2_500_000},
            kelios_project::StoryCue{text:"Second.".into(),start_ticks:2_500_000,end_ticks:4_500_000}]);
        (project,id)
    }
    #[test]
    fn pending_moves_and_trims_match_committed_guide_timing_without_touching_the_project() {
        let (project,id)=fixture();
        let clip=project.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap();
        for (start,duration,operation) in [
            (3_000_000,2_000_000,EditOperation::Move{clip_id:id.clone(),delta_ticks:2_000_000}),
            (1_500_000,1_500_000,EditOperation::TrimStart{clip_id:id.clone(),delta_ticks:500_000}),
            (1_000_000,1_500_000,EditOperation::TrimEnd{clip_id:id.clone(),delta_ticks:500_000}),
        ] {
            let preview=preview_clip(clip,start,duration);
            let mut committed=project.clone();committed.apply_edit(operation).unwrap();
            let saved=committed.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==id).unwrap();
            assert_eq!(project.story_cues_for_clip(&preview),committed.story_cues_for_clip(saved));
        }
        assert_eq!(project.story_cues_for_clip(clip)[0].start_ticks,1_000_000);
    }
}
