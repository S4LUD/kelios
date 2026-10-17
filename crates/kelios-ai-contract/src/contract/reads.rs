use super::*;

/// Native-owned permission, never deserialized from a model tool call.
#[derive(Default)]
pub struct ReadPermission {
    pub transcript: Option<(String, u64, u64)>,
}
pub fn read(
    project: &ProjectManifest,
    call: ValidatedCall,
    permission: &ReadPermission,
) -> Result<Value, String> {
    use ValidatedCall::*;
    let value = match call {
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
            json!({"timebase":project.timebase,"duration_ticks":project.duration_ticks.to_string(),"frame_rate":project.frame_rate,"canvas":project.output_canvas,"adjustments":project.video_adjustments,"captions_enabled":project.captions_enabled,"caption_style":project.caption_style,"track_count":project.tracks.len(),"asset_count":project.assets.len(),"transcript_count":project.transcripts.len(),"recording_source_asset_id":project.recording_source_asset_id,"transcript_permission":permission.transcript.as_ref().map(|(id,start,end)|json!({"transcript_id":id,"start_ticks":start.to_string(),"end_ticks":end.to_string()}))})
        }
        Tracks(a) => {
            json!({"total":project.tracks.len(),"offset":a.offset,"items":project.tracks.iter().skip(a.offset).take(a.limit).map(|t|json!({"id":t.id,"kind":t.kind,"muted":t.muted,"clip_count":t.clips.len()})).collect::<Vec<_>>()})
        }
        Clips(a) => {
            let clips = project
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter().map(move |c| (t, c)));
            let total: usize = project.tracks.iter().map(|t| t.clips.len()).sum();
            let items: Vec<_> = clips.skip(a.offset).take(a.limit).map(|(t,c)| {
                let mut visual=serde_json::to_value(c.visual).expect("visual settings serialize");
                visual["animation_duration_ticks"]=json!(c.visual.animation_duration_ticks.to_string());
                json!({"id":c.id,"track_id":t.id,"asset_id":c.asset_id,"start_ticks":c.timeline_start_ticks.to_string(),"duration_ticks":c.duration_ticks.to_string(),"source_start_ticks":c.source_start_ticks.to_string(),"source_duration_ticks":c.source_duration_ticks().to_string(),"speed_milli":c.speed_milli,"visual":visual,"audio":{"gain_milli":c.audio.gain_milli,"muted":c.audio.muted,"fade_in_ticks":c.audio.fade_in_ticks.to_string(),"fade_out_ticks":c.audio.fade_out_ticks.to_string()}})
            }).collect();
            json!({"total":total,"offset":a.offset,"items":items})
        }
        Assets(a) => {
            json!({"total":project.assets.len(),"offset":a.offset,"items":project.assets.iter().skip(a.offset).take(a.limit).map(|asset|json!({"id":asset.id,"kind":asset.kind,"duration_ticks":asset.duration_ticks.to_string(),"generated":asset.generated,"element":asset.is_element})).collect::<Vec<_>>() })
        }
        Transcript(a) => {
            let (start, end) = (a.start.value()?, a.end.value()?);
            let Some((id, allowed_start, allowed_end)) = &permission.transcript else {
                return Err("transcript permission required".into());
            };
            if id != &a.transcript.0 || start >= end || start < *allowed_start || end > *allowed_end
            {
                return Err("transcript range exceeds consent".into());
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
