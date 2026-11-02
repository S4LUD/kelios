use super::*;

pub fn validate_workflow(project:&ProjectManifest,a:&EditorWorkflow)->Result<(),String> {
    if matches!(a.action.as_str(),"export_video"|"batch_export")&&!project.has_timeline_content(){return Err("add timeline content before exporting".into());}
    if a.quality.is_some()&&!matches!(a.action.as_str(),"export_video"|"batch_export"){return Err("export quality is only valid for video export workflows".into());}
    if (a.enhancement_mode.is_some()||a.noise_backend.is_some())&&a.action!="enhance_voice"{return Err("enhancement settings require enhance_voice".into());}
    if let Some(clip)=&a.clip {
        let exists=project.tracks.iter().flat_map(|t|&t.clips).any(|c|c.id==clip.0)
            || project.transcripts.iter().flat_map(|t|&t.segments).any(|s|format!("caption-segment:{}",s.id)==clip.0);
        if !exists{return Err("workflow target is not in the current project".into());}
        match a.action.as_str() {
            "voiceover" if !clip.0.starts_with("caption-segment:")=>return Err("voiceover clip must target a caption; use script and at for standalone narration".into()),
            "generate_captions"|"sync_caption_words"|"enhance_voice"=>{
                if !project.tracks.iter().any(|t|matches!(t.kind,TrackKind::Microphone|TrackKind::SystemAudio|TrackKind::Audio|TrackKind::GeneratedVoice|TrackKind::SoundEffects)&&t.clips.iter().any(|c|c.id==clip.0)) {
                    return Err("choose a clip from a spoken-audio track for this workflow".into());
                }
            },
            "voiceover"|"export_audio"=>{},
            _=>return Err("this workflow has no clip target; omit clip".into()),
        }
    }
    if a.action=="export_audio" && a.clip.as_ref().is_none_or(|id|!project.tracks.iter().flat_map(|t|&t.clips).any(|c|c.id==id.0&&project.assets.iter().any(|asset|asset.id==c.asset_id&&asset.kind==AssetKind::Audio))) {
        return Err("export_audio requires an imported or generated audio clip".into());
    }
    if a.action!="voiceover" && (a.script.is_some()||a.guidance.is_some()||a.engine.is_some()||a.voice_mode.is_some()||a.at.is_some()||a.voice_id.is_some()||a.story.is_some()||a.create_captions.is_some()) {
        return Err("voice settings are only valid for the voiceover workflow".into());
    }
    if a.engine.as_deref()==Some("kokoro")&&a.voice_mode.as_deref().is_some_and(|m|m!="narration") {
        return Err("voice design and cloning require VoxCPM2".into());
    }
    if a.voice_id.is_some()&&a.engine.as_deref()==Some("voxcpm2"){return Err("named speaker presets are Kokoro-only; use VoxCPM2 voice design or cloning".into());}
    if a.guidance.as_ref().is_some_and(|g|!g.trim().is_empty())&&(a.engine.as_deref()==Some("kokoro")||a.voice_mode.as_deref()==Some("narration")) {return Err("delivery guidance requires VoxCPM2 voice design or cloning".into());}
    if let Some(at)=&a.at {at.value()?;}
    Ok(())
}

pub(super) fn scope(a:FilterScope)->VideoFilterScope {
    match a.clip {Some(clip)=>VideoFilterScope::Clip {track_id:a.track.0,clip_id:clip.0},None=>VideoFilterScope::Track {track_id:a.track.0}}
}
fn enum_value<T:serde::de::DeserializeOwned>(s:&str)->Result<T,String> {
    serde_json::from_value(json!(s)).map_err(|_|"unsupported setting".into())
}
pub(super) fn operation(call:ValidatedCall)->Result<EditOperation,String> {
    use ValidatedCall::*;
    Ok(match call {
        FitCaptionSpan(a)=>EditOperation::FitMediaToCaptions {clip_id:a.clip.0,transcript_id:a.transcript.0,first_segment_id:a.first.0,last_segment_id:a.last.map(|id|id.0),adjust_neighbors:a.adjust_neighbors},
        SetPause(a)=>EditOperation::SetTimelinePause {pause:TimelinePause {id:a.id.0,at_ticks:a.at.value()?,duration_ticks:a.duration.value()?}},
        RemovePause(a)=>EditOperation::RemoveTimelinePause {id:a.id.0},
        Link(a)=>EditOperation::LinkClips {ids:a.ids.into_iter().map(|v|v.0).collect()},
        Unlink(a)=>EditOperation::UnlinkClips {ids:a.ids.into_iter().map(|v|v.0).collect()},
        DeleteSelection(a)=>EditOperation::DeleteSelection {ids:a.ids.into_iter().map(|v|v.0).collect()},
        TransformSelection(a)=>EditOperation::TransformSelection {ids:a.ids.into_iter().map(|v|v.0).collect(),mode:enum_value(&a.mode)?,delta_ticks:a.delta_ticks},
        ClipSpeed(a)=>EditOperation::SetClipSpeed {clip_id:a.clip.0,speed_milli:a.speed_milli},
        Stitch(a)=>EditOperation::StitchTrack {track_id:a.track.0},
        AdjustEdge(a)=>if a.edge=="start" {EditOperation::TrimStart {clip_id:a.clip.0,delta_ticks:a.delta_ticks}}else{EditOperation::TrimEnd {clip_id:a.clip.0,delta_ticks:a.delta_ticks}},
        DuplicateVideo(a)=>EditOperation::DuplicateVideo {clip_id:a.clip.0},
        DuplicateAudio(a)=>EditOperation::DuplicateAudio {clip_id:a.clip.0},
        DuplicateElement(a)=>EditOperation::DuplicateElement {clip_id:a.clip.0},
        MoveAudio(a)=>EditOperation::MoveAudioToTrack {clip_id:a.clip.0,track_id:a.track.0,timeline_start_ticks:a.at.value()?},
        MoveElement(a)=>EditOperation::MoveElementToTrack {clip_id:a.clip.0,track_id:a.track.0,timeline_start_ticks:a.at.value()?},
        TrimAudio(a)=>EditOperation::TrimAudioToVideoEnd {clip_id:a.clip.0},
        Crop(a)=>EditOperation::SetCrop {clip_id:a.clip.0,left:a.left,top:a.top,right:a.right,bottom:a.bottom},
        Visual(a)=>EditOperation::SetVisual {clip_id:a.clip.0,position_x_milli:a.x_milli,position_y_milli:a.y_milli,scale_milli:a.scale_milli,opacity_milli:a.opacity_milli},
        ScopedAdjustment(a)=>{
            if a.value<a.property.0.minimum(){return Err("property value is outside its range".into());}
            EditOperation::SetScopedVideoAdjustment {scope:scope(a.scope),property:a.property.0,value:a.value}
        },
        ResetScoped(a)=>EditOperation::ResetScopedVideoAdjustments {scope:scope(a)},
        Preset(a)=>{
            let settings=kelios_project::filter_presets::presets().iter().find(|p|p.id==a.preset).ok_or("unknown filter preset; read get_filter_presets first")?.settings;
            EditOperation::SetScopedVideoAdjustments {scope:scope(a.scope),settings}
        },
        Transitions(a)=>{
            let scope=match (a.from_clip,a.to_clip) {
                (None,None)=>TransitionEditScope::AllCuts {track_id:a.track.0},
                (Some(from),Some(to))=>TransitionEditScope::Cut {track_id:a.track.0,from_clip_id:from.0,to_clip_id:to.0},
                _=>return Err("supply both adjacent clips or neither for all cuts".into()),
            };
            let duration=a.duration.value()?;
            let transition=if a.kind=="none" {None}else{Some(ClipTransition {kind:enum_value(&a.kind)?,duration_ticks:duration,speed_base_duration_ticks:None,inserted:false})};
            EditOperation::SetTransitions {scope,transition}
        },
        Blur(a)=>EditOperation::PatchElementVisual {clip_id:a.clip.0,patch:ElementVisualPatch {
            position_x_milli:Some(a.x_milli),position_y_milli:Some(a.y_milli),scale_milli:Some(a.width_milli),
            region_blur:Some(RegionBlur {height_milli:a.height_milli,strength_percent:a.strength_percent}),..Default::default()}},
        Reels(a)=>EditOperation::SetReelsLayout {layout:enum_value(&a.layout)?},
        Ambient(a)=>EditOperation::SetCanvasAmbient {settings:CanvasAmbient {mode:enum_value(&a.mode)?,blur_percent:a.blur_percent,dim_percent:a.dim_percent}},
        Pattern(a)=>EditOperation::SetCanvasPattern {settings:a.asset.map(|asset|CanvasPattern {asset_id:asset.0,size_percent:a.size_percent,spacing_percent:a.spacing_percent})},
        Framing(a)=>EditOperation::SetCanvasFraming {settings:CanvasFraming {fit:enum_value(&a.fit)?,x_percent:a.x_percent,y_percent:a.y_percent}},
        Follow(a)=>EditOperation::SetCanvasFollow {settings:if a.mode=="none"{None}else{Some(CanvasFollowSettings {mode:enum_value(&a.mode)?,source_aspect_milli:a.source_aspect_milli})}},
        Highlight(a)=>EditOperation::SetCaptionHighlight {enabled:a.enabled,color_rgb:a.color_rgb},
        CaptionTiming(a)=>EditOperation::SetCaptionTiming {segment_id:a.segment.0,start_ticks:a.start.value()?,end_ticks:a.end.value()?},
        CaptionUpdate(a)=>EditOperation::UpdateCaption {transcript_id:a.transcript.0,segment_id:a.segment.0,text:a.text,start_ticks:a.start.value()?,end_ticks:a.end.value()?},
        _=>return Err("tool does not produce an editing operation".into()),
    })
}
