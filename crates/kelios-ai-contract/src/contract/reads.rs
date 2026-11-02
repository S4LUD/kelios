use super::*;

/// Native-owned permission, never deserialized from a model tool call.
#[derive(Default)]
pub struct ReadPermission {
    /// Current-project caption text, exposed on demand by native chat tools.
    pub project_transcripts:bool,
    pub transcript: Option<(String, u64, u64)>,
}
pub fn read(
    project: &ProjectManifest,
    call: ValidatedCall,
    permission: &ReadPermission,
) -> Result<Value, String> {
    use ValidatedCall::*;
    let value = match call {
        EditingSkill(a) => skills::load(a.skill),
        Links(a)=>json!({"total":project.linked_clips.len(),"offset":a.offset,"items":project.linked_clips.iter().skip(a.offset).take(a.limit).collect::<Vec<_>>()}),
        ElementDesigns(a)=>json!({"total":project.element_designs.len(),"offset":a.offset,"items":project.element_designs.iter().skip(a.offset).take(a.limit).map(|(asset,d)|json!({"asset":asset,"kind":d.kind,"font_family":d.font_family,"text_size_percent":d.text_size_percent,"style":d.text_style})).collect::<Vec<_>>()}),
        Pauses(a)=>{
            let map=project.pause_map();
            json!({"total":project.timeline_pauses.len(),"offset":a.offset,"clock":"base_project","output_duration_ticks":map.output_duration_ticks.to_string(),"items":map.spans.iter().skip(a.offset).take(a.limit).map(|p|json!({"id":p.id,"at_ticks":p.at_ticks.to_string(),"duration_ticks":p.duration_ticks.to_string(),"output_start_ticks":p.output_start_ticks.to_string(),"output_end_ticks":p.output_end_ticks.to_string()})).collect::<Vec<_>>()})
        },
        Presets(a)=>{
            let presets=kelios_project::filter_presets::presets();
            json!({"total":presets.len(),"offset":a.offset,"items":presets.iter().skip(a.offset).take(a.limit).map(|p|json!({"id":p.id,"name":p.name,"category":p.category,"settings":p.settings})).collect::<Vec<_>>()})
        },
        NarrationGuides(a)=>{
            let guides=||project.tracks.iter().flat_map(|track|track.clips.iter().flat_map(move|clip|
                project.story_cues_for_clip(clip).into_iter().enumerate().map(move|(index,cue)|(track,clip,index,cue))));
            json!({"total":guides().count(),"offset":a.offset,"clock":"base_project","timebase":project.timebase,
                "items":guides().skip(a.offset).take(a.limit).map(|(track,clip,index,cue)|json!({"track":track.id,"clip":clip.id,"asset":clip.asset_id,"guide_index":index,
                    "start_ticks":cue.start_ticks.to_string(),"end_ticks":cue.end_ticks.to_string(),
                    "text":if permission.project_transcripts{Some(cue.text)}else{None}})).collect::<Vec<_>>()})
        },
        CaptionSegments(a)=>{
            let segments=project.transcripts.iter().flat_map(|t|t.segments.iter().enumerate().map(move|(index,s)|(t,index+1,s)));
            let total=segments.clone().count();
            json!({"total":total,"offset":a.offset,"items":segments.skip(a.offset).take(a.limit).map(|(t,ordinal,s)|{
                let allowed=permission.project_transcripts||permission.transcript.as_ref().is_some_and(|(id,start,end)|id==&t.id&&s.start_ticks>=*start&&s.end_ticks<=*end);
                let text=s.text();
                let intervals=project.caption_speech_word_intervals(s);
                let phrase_timing=if intervals.is_empty() {
                    json!({"status":"word_sync_required","exact":false,"reason":"Sentence bounds and existing media cuts do not establish internal phrase timing. Do not estimate it.","next_tool":"open_editor_workflow","action":"sync_caption_words"})
                }else {
                    json!({"status":"aligned","exact":true,"clock":"base_project","words":if allowed{Some(intervals.into_iter().map(|(a,b,start,end)|json!({"text":&text[a..b],"start_ticks":start.to_string(),"end_ticks":end.to_string()})).collect::<Vec<_>>())}else{None}})
                };
                json!({"transcript":t.id,"segment":s.id,"timeline_ordinal":ordinal,"selection_id":format!("caption-segment:{}",s.id),"start_ticks":s.start_ticks.to_string(),"end_ticks":s.end_ticks.to_string(),"linked_media":s.linked_media,"text":if allowed{Some(s.words.iter().map(|w|w.text.as_str()).collect::<Vec<_>>().join(" "))}else{None},"word_count":s.words.len(),"phrase_timing":phrase_timing,"word_sync":match project.caption_sync_state(s){CaptionSyncState::Aligned=>"aligned",CaptionSyncState::Outdated=>"outdated",CaptionSyncState::Estimated=>"estimated"}})
            }).collect::<Vec<_>>()})
        },
        SelectTools(a) => {
            if a.names.iter().any(|n| {
                !capabilities()
                    .iter()
                    .any(|c| c.name == n.0 && c.name != "select_tools")
            }) {
                return Err("unknown capability selection".into());
            }
            json!({"selected":a.names.iter().map(|n|&n.0).collect::<Vec<_>>()})
        }
        Zooms(a) => {
            let resolved = project.timeline_auto_zoom();
            let segments = resolved
                .as_ref()
                .map(|p| p.segments.as_slice())
                .unwrap_or_default();
            let source=project.zoom_overrides.iter().map(|v|json!({"id":v.id,"clock":"recording_source","kind":"override","start_ticks":v.start_ticks.to_string(),"end_ticks":v.end_ticks.to_string(),"enter_ticks":v.enter_ticks.to_string(),"exit_ticks":v.exit_ticks.to_string(),"scale_milli":v.scale_milli,"focus_x":v.focus_x,"focus_y":v.focus_y}));
            let timeline=segments.iter().map(|v|json!({"clock":"timeline","kind":"resolved","start_ticks":v.start_ticks.to_string(),"end_ticks":v.end_ticks.to_string(),"enter_until_ticks":v.enter_until_ticks.to_string(),"hold_until_ticks":v.hold_until_ticks.to_string(),"scale_milli":v.scale_milli,"focus":v.focus.iter().map(|p|json!({"at_ticks":p.at_ticks.to_string(),"x":p.x,"y":p.y})).collect::<Vec<_>>()}));
            json!({"total":project.zoom_overrides.len()+segments.len(),"offset":a.offset,"items":source.chain(timeline).skip(a.offset).take(a.limit).collect::<Vec<_>>()})
        }
        Drawings(a) => {
            let doc = project
                .drawing_document(&a.asset.0)
                .ok_or("drawing document requires native loading")?;
            json!({"total":doc.snapshots.len(),"offset":a.offset,"clock":"annotation_source","items":doc.snapshots.iter().skip(a.offset).take(a.limit).map(|s|json!({"at_ticks":s.at_ticks.to_string(),"view_box":s.view_box,"strokes":s.strokes.iter().map(|v|json!({"id":v.id.to_string(),"tool":v.tool,"color":v.color,"width_milli":v.width_milli,"points":v.points})).collect::<Vec<_>>()})).collect::<Vec<_>>()})
        }
        Project(_) => {
            json!({"timebase":project.timebase,"duration_ticks":project.duration_ticks.to_string(),"output_duration_ticks":project.pause_map().output_duration_ticks.to_string(),"pause_count":project.timeline_pauses.len(),"link_group_count":project.linked_clips.len(),"frame_rate":project.frame_rate,"canvas":project.output_canvas,"canvas_pattern":project.canvas_pattern,"canvas_follow":project.canvas_follow.as_ref().map(|p|p.settings),"adjustments":project.video_adjustments,"caption_highlight":project.caption_highlight,"captions_enabled":project.captions_enabled,"caption_style":project.caption_style,"track_count":project.tracks.len(),"asset_count":project.assets.len(),"transcript_count":project.transcripts.len(),"recording_source_asset_id":project.recording_source_asset_id,"project_transcript_access":permission.project_transcripts,"transcript_permission":permission.transcript.as_ref().map(|(id,start,end)|json!({"transcript_id":id,"start_ticks":start.to_string(),"end_ticks":end.to_string()}))})
        }
        Tracks(a) => {
            json!({"total":project.tracks.len(),"offset":a.offset,"items":project.tracks.iter().skip(a.offset).take(a.limit).map(|t|json!({"id":t.id,"kind":t.kind,"muted":t.muted,"clip_count":t.clips.len()})).collect::<Vec<_>>()})
        }
        Clips(a) => {
            let clips = project
                .tracks
                .iter()
                .flat_map(|t| {
                    let mut ordered=t.clips.iter().collect::<Vec<_>>();
                    ordered.sort_by_key(|clip|(clip.timeline_start_ticks,clip.id.as_str()));
                    ordered.into_iter().enumerate().map(move |(index,c)| (t,index+1,c))
                });
            let total: usize = project.tracks.iter().map(|t| t.clips.len()).sum();
            let items: Vec<_> = clips.skip(a.offset).take(a.limit).map(|(t,ordinal,c)| {
                let mut visual=serde_json::to_value(c.visual).expect("visual settings serialize");
                visual["animation_duration_ticks"]=json!(c.visual.animation_duration_ticks.to_string());
                json!({"id":c.id,"track_id":t.id,"track_kind":t.kind,"timeline_ordinal":ordinal,"asset_kind":project.assets.iter().find(|asset|asset.id==c.asset_id).map(|asset|asset.kind),"asset_id":c.asset_id,"start_ticks":c.timeline_start_ticks.to_string(),"duration_ticks":c.duration_ticks.to_string(),"source_start_ticks":c.source_start_ticks.to_string(),"source_duration_ticks":c.source_duration_ticks().to_string(),"speed_milli":c.speed_milli,"transition_out":c.transition_out.map(|v|json!({"kind":v.kind,"duration_ticks":v.duration_ticks.to_string()})),"clip_adjustments":project.clip_video_adjustments.get(&c.id),"visual":visual,"audio":{"gain_milli":c.audio.gain_milli,"muted":c.audio.muted,"fade_in_ticks":c.audio.fade_in_ticks.to_string(),"fade_out_ticks":c.audio.fade_out_ticks.to_string()}})
            }).collect();
            json!({"total":total,"offset":a.offset,"items":items})
        }
        Assets(a) => {
            let placed=project.tracks.iter().flat_map(|t|t.clips.iter().map(|c|c.asset_id.as_str())).collect::<std::collections::HashSet<_>>();
            let assets=||project.assets.iter().filter(|asset|a.scope==AssetScope::Library||placed.contains(asset.id.as_str()));
            json!({"scope":a.scope,"total":assets().count(),"offset":a.offset,"items":assets().skip(a.offset).take(a.limit).map(|asset|json!({"id":asset.id,"kind":asset.kind,"duration_ticks":asset.duration_ticks.to_string(),"generated":asset.generated,"element":asset.is_element})).collect::<Vec<_>>() })
        }
        Transcript(a) => {
            let (start, end) = (a.start.value()?, a.end.value()?);
            if start>=end||end>project.duration_ticks {return Err("transcript range exceeds project".into());}
            if !permission.project_transcripts {
                let Some((id,allowed_start,allowed_end))=&permission.transcript else {return Err("transcript permission required".into());};
                if id!=&a.transcript.0||start<*allowed_start||end>*allowed_end {return Err("transcript range exceeds consent".into());}
            }
            let transcript = project
                .transcripts
                .iter()
                .find(|t| t.id == a.transcript.0)
                .ok_or("transcript unavailable")?;
            let words = transcript
                .segments
                .iter()
                .flat_map(|s| s.words.iter().map(move |w| (s, w)))
                .filter(|(_, w)| w.start_ticks >= start && w.end_ticks <= end);
            let total = words.clone().count();
            json!({"total":total,"offset":a.offset,"source_track_id":transcript.source_track_id,
                "evidence":{"kind":"stored_transcript","clock":"candidate_timeline","audio_alignment":"unverified","limitations":"Imported subtitle word times may be estimated. Text and stored timing are not proof of audible speech, silence, mistakes or intentional pauses."},
                "items":words.skip(a.offset).take(a.limit).map(|(s,w)|json!({"id":w.id,"segment_id":s.id,"linked_media":s.linked_media,"text":w.text,"start_ticks":w.start_ticks.to_string(),"end_ticks":w.end_ticks.to_string()})).collect::<Vec<_>>()})
        }
        _ => return Err("mutation tool cannot run as a read".into()),
    };
    if serde_json::to_vec(&value)
        .map_err(|_| "invalid read response")?
        .len()
        > MAX_RESPONSE_BYTES
    {
        return Err("read response exceeds limits; request a smaller page".into());
    }
    Ok(value)
}
