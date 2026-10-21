//! Whole-track transcription planning in source time, with words reconciled
//! into the edited timeline. No provider, credentials or project mutation.
use super::*;

impl ProjectManifest {
    pub fn is_generated_voiceover(asset: &ProjectAsset) -> bool {
        asset.kind==AssetKind::Audio && asset.generated && asset.id.starts_with("voice-")
            && asset.relative_path.rsplit('/').next().is_some_and(|name|name==format!("{}.wav",asset.id))
    }

    pub fn asset_is_in_use(&self,id:&str) -> bool {
        self.tracks.iter().flat_map(|t|&t.clips).any(|c|c.asset_id==id)
            || self.recording_source_asset_id.as_deref()==Some(id)
            || self.canvas_pattern.as_ref().is_some_and(|pattern|pattern.asset_id==id)
            || self.original_audio_assets.contains_key(id) || self.original_audio_assets.values().any(|v|v==id)
    }

    /// Only generated narration is disposable. Imported audio, recording stems
    /// and shared/derived sources stay available. File removal is native-owned.
    pub fn retire_unused_voiceovers(&mut self) {
        let removed=self.assets.iter().filter(|a|Self::is_generated_voiceover(a) && !self.asset_is_in_use(&a.id)).map(|a|(a.id.clone(),a.relative_path.clone())).collect::<Vec<_>>();
        let ids=removed.iter().map(|(id,_)|id.as_str()).collect::<HashSet<_>>();
        self.assets.retain(|a|!ids.contains(a.id.as_str()));
        for (_,path) in removed {if !self.retired_voice_files.contains(&path){self.retired_voice_files.push(path);}}
    }
    /// Source-time budget for speech that occupies the visible caption window
    /// at the current whole-track speed. Never borrow gaps or move captions.
    pub fn caption_voice_span_limit(&self,transcript_id:&str,index:usize)->Result<u64,String> {
        let track=self.transcripts.iter().find(|track|track.id==transcript_id).ok_or("Captions are unavailable.")?;
        let segment=track.segments.get(index).ok_or("Caption is unavailable.")?;
        if segment.end_ticks>self.duration_ticks {return Err("Caption timing is outside the video.".into());}
        let span=segment.end_ticks.checked_sub(segment.start_ticks).filter(|span|*span>0).ok_or("Caption timing is invalid.")?;
        u64::try_from((u128::from(span)*u128::from(self.whole_track_speed_milli())+500)/1000)
            .map(|span|span.max(1)).map_err(|_|"Caption timing is too large.".into())
    }
    /// Each voice asset retains natural source speech, padded to the baseline
    /// caption budget. Its clip inherits whole-track speed without double fitting.
    /// Replaces only the explicitly owned caption voice lane; music and other
    /// imported audio remain untouched. Publication remains caller-transactional.
    pub fn install_caption_voice(&mut self,transcript_id:&str,track_id:String,asset_ids:&[String])->Result<(),String> {
        let transcript=self.transcripts.iter().find(|t|t.id==transcript_id).ok_or("Captions are unavailable.")?.clone();
        if transcript.segments.len()!=asset_ids.len() || asset_ids.is_empty() {return Err("Created voice does not match these captions.".into());}
        let mut candidate=self.clone();
        let owned=std::mem::take(&mut candidate.caption_voice_clip_ids).into_iter().collect::<HashSet<_>>();
        let generated_audio=candidate.assets.iter().filter(|a|a.kind==AssetKind::Audio && a.generated).map(|a|a.id.as_str()).collect::<HashSet<_>>();
        for track in &mut candidate.tracks {track.clips.retain(|clip|!owned.contains(&clip.id) || !generated_audio.contains(clip.asset_id.as_str()));}
        candidate.tracks.retain(|track|track.kind!=TrackKind::Audio || !track.clips.is_empty());
        candidate.caption_voice_track_id=None;
        if candidate.tracks.iter().any(|t|t.id==track_id) {return Err("Voice track already exists.".into());}
        let mut clips=Vec::new();
        for (index,(segment,asset_id)) in transcript.segments.iter().zip(asset_ids).enumerate() {
            let asset=candidate.assets.iter().find(|a|&a.id==asset_id).ok_or("Created voice is missing.")?;
            let duration=asset.duration_ticks;
            if asset.kind!=AssetKind::Audio || !asset.generated
                || duration!=self.caption_voice_span_limit(transcript_id,index)? {return Err("Created voice has incorrect timing.".into());}
            clips.push(TimelineClip{id:format!("clip-{asset_id}"),asset_id:asset_id.clone(),timeline_start_ticks:segment.start_ticks,
                source_start_ticks:0,duration_ticks:segment.end_ticks-segment.start_ticks,
                source_duration_ticks:Some(duration),speed_milli:self.whole_track_speed_milli(),
                visual:Default::default(),audio:Default::default(),transition_out:None});
        }
        candidate.caption_voice_track_id=Some(track_id.clone());
        candidate.caption_voice_clip_ids=clips.iter().map(|clip|clip.id.clone()).collect();
        candidate.tracks.push(ProjectTrack{id:track_id,kind:TrackKind::Audio,name:"Caption voice".into(),muted:false,clips});
        candidate.retire_unused_voiceovers();
        candidate.validate().map_err(|e|e.to_string())?;*self=candidate;Ok(())
    }
    /// Context-menu creation is additive: never replace another caption's
    /// narration (including legacy voice lanes without per-caption ownership).
    pub fn install_caption_segment_voice(&mut self,transcript_id:&str,segment_id:&str,track_id:String,asset_ids:&[String])->Result<(),String> {
        let transcript=self.transcripts.iter().find(|t|t.id==transcript_id).ok_or("Captions are unavailable.")?;
        let (index,segment)=transcript.segments.iter().enumerate().find(|(_,s)|s.id==segment_id)
            .ok_or("The selected caption no longer exists. Select it again.")?;
        if asset_ids.len()!=1 {return Err("Created voice does not match the selected caption.".into());}
        let asset=self.assets.iter().find(|a|a.id==asset_ids[0]).ok_or("Created voice is missing.")?;
        let duration=asset.duration_ticks;
        if asset.kind!=AssetKind::Audio || !asset.generated || duration!=self.caption_voice_span_limit(transcript_id,index)? {
            return Err("Created voice has incorrect timing.".into());
        }
        let clip_id=format!("clip-{}",asset.id);
        if self.tracks.iter().any(|t|t.id==track_id || t.clips.iter().any(|c|c.id==clip_id)) {
            return Err("Voice track or clip already exists.".into());
        }
        let clip=TimelineClip{id:clip_id.clone(),asset_id:asset.id.clone(),timeline_start_ticks:segment.start_ticks,
            source_start_ticks:0,duration_ticks:segment.end_ticks-segment.start_ticks,
            source_duration_ticks:Some(duration),speed_milli:self.whole_track_speed_milli(),
            visual:Default::default(),audio:Default::default(),transition_out:None};
        let mut candidate=self.clone();
        candidate.caption_voice_clip_ids.push(clip_id);
        candidate.caption_voice_track_id=Some(track_id.clone());
        candidate.tracks.push(ProjectTrack{id:track_id,kind:TrackKind::Audio,name:"Caption voice".into(),muted:false,clips:vec![clip]});
        candidate.validate().map_err(|e|e.to_string())?;
        *self=candidate;Ok(())
    }
    pub fn original_audio_asset(&self,id:&str)->Result<&ProjectAsset,String> {
        let mut current=id;
        let mut seen=HashSet::new();
        while let Some(original)=self.original_audio_assets.get(current) {
            if !seen.insert(current) {return Err("Original audio reference is invalid.".into());}
            current=original;
        }
        self.assets.iter().find(|asset|asset.id==current).ok_or_else(||"Original audio is unavailable.".into())
    }
}

#[derive(Clone, Debug)]
pub struct CaptionChunk {
    pub clip: TimelineClip,
    pub start: u64,
    pub end: u64,
}
pub fn caption_chunks(
    project: &ProjectManifest,
    track_id: &str,
) -> Result<Vec<CaptionChunk>, String> {
    project.validate().map_err(|e| e.to_string())?;
    let track = project
        .tracks
        .iter()
        .find(|t| {
            t.id == track_id
                && matches!(
                    t.kind,
                    TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::GeneratedVoice
                        | TrackKind::Audio
                        | TrackKind::SoundEffects
                )
        })
        .ok_or("Choose an audio track.")?;
    if track.muted {
        return Err("Unmute the selected audio track before generating captions.".into());
    }
    // Short model windows bound CPU attention memory. The native decoder adds
    // source context around each window without changing its owned time span.
    let step = u64::from(project.timebase.ticks_per_second) * 25;
    let mut chunks = Vec::new();
    let mut clips = track.clips.clone();
    clips.sort_by_key(|clip| clip.timeline_start_ticks);
    for clip in clips {
        let end = clip
            .source_start_ticks
            .checked_add(clip.source_duration_ticks())
            .ok_or("Audio range overflow.")?;
        let mut start = clip.source_start_ticks;
        while start < end {
            let next = start.saturating_add(step).min(end);
            chunks.push(CaptionChunk {
                clip: clip.clone(),
                start,
                end: next,
            });
            start = next;
        }
    }
    if chunks.is_empty() {
        return Err("This audio track has no clips.".into());
    }
    Ok(chunks)
}
pub fn caption_word(
    chunk: &CaptionChunk,
    text: String,
    start: u64,
    end: u64,
    index: usize,
) -> Result<TranscriptWord, String> {
    if text.trim().is_empty()
        || text.chars().any(char::is_control)
        || start < chunk.start
        || end > chunk.end
        || end <= start
    {
        return Err("Invalid transcription word or timestamp.".into());
    }
    let a = chunk.clip.timeline_start_ticks
        + chunk
            .clip
            .timeline_offset_at(start - chunk.clip.source_start_ticks);
    let b = chunk.clip.timeline_start_ticks
        + chunk
            .clip
            .timeline_offset_at(end - chunk.clip.source_start_ticks);
    if b <= a {
        return Err("Transcription word is too short at this clip speed.".into());
    }
    Ok(TranscriptWord {
        id: format!("caption-word-{index}"),
        text,
        start_ticks: a,
        end_ticks: b,
    })
}
pub fn generated_captions(
    track_id: String,
    words: Vec<TranscriptWord>,
    ticks: u32,
) -> Result<TranscriptTrack, String> {
    if words.is_empty() {
        return Err("No timestamped speech was detected. Existing captions were kept.".into());
    }
    let mut segments: Vec<TranscriptSegment> = Vec::new();
    for word in words {
        if let Some(last) = segments.last_mut() {
            if word.start_ticks < last.end_ticks {
                return Err("Transcription contains overlapping word timestamps.".into());
            }
            let sentence_ended = last
                .words
                .last()
                .is_some_and(|w| w.text.ends_with(['.', '!', '?']));
            if last.words.len() < 8
                && !sentence_ended
                && word.end_ticks - last.start_ticks <= u64::from(ticks) * 4
                && word.start_ticks - last.end_ticks <= u64::from(ticks) / 2
            {
                last.end_ticks = word.end_ticks;
                last.words.push(word);
                continue;
            }
        }
        segments.push(TranscriptSegment {
            id: format!("caption-segment-{}", segments.len()),
            start_ticks: word.start_ticks,
            end_ticks: word.end_ticks,
            // Captions are not evidence of an editing mistake. Deleting them
            // must not silently remove the underlying recording.
            linked_media: false,
            words: vec![word],
        });
    }
    Ok(TranscriptTrack {
        id: "generated-captions".into(),
        language: "und".into(),
        source_track_id: Some(track_id),
        segments,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_caption_voice_keeps_other_captions_and_existing_audio() {
        let mut p=ProjectManifest::new("selected-voice",10.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        for (start,end,text) in [(0,1_000_000,"First"),(3_000_000,5_000_000,"Second")] {
            p.apply_edit(EditOperation::AddCaption{start_ticks:start,end_ticks:end,text:text.into()}).unwrap();
        }
        let transcript=p.transcripts[0].id.clone();
        let second=p.transcripts[0].segments[1].id.clone();
        for (id,duration) in [("first-voice",1_000_000),("second-voice",2_000_000),("selected-voice",2_000_000)] {
            p.assets.push(ProjectAsset{id:id.into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,
                relative_path:format!("{id}.wav"),duration_ticks:duration,waveform:None});
        }
        p.install_caption_voice(&transcript,"existing".into(),&["first-voice".into(),"second-voice".into()]).unwrap();
        let before=p.clone();
        p.install_caption_segment_voice(&transcript,&second,"selected".into(),&["selected-voice".into()]).unwrap();
        assert_eq!(p.transcripts,before.transcripts);
        assert_eq!(p.duration_ticks,before.duration_ticks);
        for track in &before.tracks {assert_eq!(p.tracks.iter().find(|t|t.id==track.id),Some(track));}
        let clips=&p.tracks.iter().find(|t|t.id=="selected").unwrap().clips;
        assert_eq!(clips.len(),1);
        assert_eq!((clips[0].timeline_start_ticks,clips[0].duration_ticks),(3_000_000,2_000_000));
        assert!(before.caption_voice_clip_ids.iter().all(|id|p.caption_voice_clip_ids.contains(id)));
        let unchanged=p.clone();
        assert!(p.install_caption_segment_voice(&transcript,"missing","bad".into(),&["selected-voice".into()]).is_err());
        assert_eq!(p,unchanged);
        assert!(p.install_caption_segment_voice(&transcript,&second,"bad".into(),&["first-voice".into()]).is_err());
        assert_eq!(p,unchanged);
    }
    #[test]
    fn previous_projects_migrate_without_changing_caption_times() {
        let mut p=ProjectManifest::new("upgrade",10.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        p.apply_edit(EditOperation::AddCaption{start_ticks:2_000_000,end_ticks:3_000_000,text:"Hello".into()}).unwrap();
        let captions=p.transcripts.clone();p.schema_version=18;
        let migrated=decode_manifest(&serde_json::to_vec(&p).unwrap(),"upgrade").unwrap();
        assert_eq!(migrated.schema_version,CURRENT_SCHEMA_VERSION);
        assert_eq!(migrated.transcripts,captions);
        assert_eq!(migrated.duration_ticks,p.duration_ticks);
    }
    #[test]
    fn caption_voice_preserves_cue_positions_gaps_and_other_audio_on_regeneration() {
        let mut p=ProjectManifest::new("dub",10.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        p.apply_edit(EditOperation::AddCaption{start_ticks:2_000_000,end_ticks:3_000_000,text:"Hello".into()}).unwrap();
        p.apply_edit(EditOperation::AddCaption{start_ticks:5_000_000,end_ticks:7_000_000,text:"Next line".into()}).unwrap();
        let transcript=p.transcripts[0].id.clone();
        let add=|p:&mut ProjectManifest,id:&str,duration:u64,generated:bool| {
            p.assets.push(ProjectAsset{id:id.into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated,
                relative_path:format!("{id}.wav"),duration_ticks:duration,waveform:None});
        };
        add(&mut p,"a",1_000_000,true);add(&mut p,"b",2_000_000,true);
        p.install_caption_voice(&transcript,"voice-1".into(),&["a".into(),"b".into()]).unwrap();
        let track=p.tracks.iter().find(|t|t.id=="voice-1").unwrap();
        assert_eq!(track.clips.iter().map(|c|(c.timeline_start_ticks,c.duration_ticks)).collect::<Vec<_>>(),vec![(2_000_000,1_000_000),(5_000_000,2_000_000)]);
        assert_eq!(p.duration_ticks,10_000_000);
        add(&mut p,"music",1_000_000,false);
        p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"music".into(),timeline_start_ticks:0,as_element:false}).unwrap();
        let captions=p.transcripts.clone();
        add(&mut p,"c",1_000_000,true);add(&mut p,"d",2_000_000,true);
        p.install_caption_voice(&transcript,"voice-2".into(),&["c".into(),"d".into()]).unwrap();
        assert!(p.tracks.iter().flat_map(|t|&t.clips).any(|c|c.asset_id=="music"));
        assert!(!p.tracks.iter().flat_map(|t|&t.clips).any(|c|c.asset_id=="a" || c.asset_id=="b"));
        assert_eq!(p.caption_voice_track_id.as_deref(),Some("voice-2"));
        let regenerated=p.tracks.iter().find(|track|track.id=="voice-2").unwrap();
        assert_eq!(regenerated.clips.iter().map(|clip|(clip.timeline_start_ticks,clip.duration_ticks,clip.speed_milli)).collect::<Vec<_>>(),vec![(2_000_000,1_000_000,1000),(5_000_000,2_000_000,1000)]);
        assert_eq!(p.transcripts,captions);
        assert_eq!(p.duration_ticks,10_000_000);
        let before=p.clone();
        assert!(p.install_caption_voice(&transcript,"bad".into(),&["a".into()]).is_err());
        assert_eq!(p,before);p.validate().unwrap();
    }
    #[test]
    fn caption_voice_rejects_overlap_and_overflow_without_replacing_existing_audio() {
        let mut project=ProjectManifest::new("voice-gaps",5.0,30);
        project.add_recording_track(TrackKind::Screen,"screen.mp4");
        project.apply_edit(EditOperation::AddCaption {start_ticks:0,end_ticks:1_000_000,text:"First".into()}).unwrap();
        project.apply_edit(EditOperation::AddCaption {start_ticks:2_000_000,end_ticks:3_000_000,text:"Second".into()}).unwrap();
        let track=project.transcripts[0].id.clone();
        assert_eq!(project.caption_voice_span_limit(&track,0).unwrap(),1_000_000);
        assert_eq!(project.caption_voice_span_limit(&track,1).unwrap(),1_000_000);
        assert!(project.caption_voice_span_limit(&track,2).is_err());
        for (a,b) in [(1_000_001,1_000_000),(1_000_000,1_000_001),(999_999,1_000_000),(2_000_000,1_000_000)] {
            let mut candidate=project.clone();
            for (id,duration) in [("a",a),("b",b)] {
                candidate.assets.push(ProjectAsset {id:id.into(),kind:AssetKind::Audio,display_name:None,is_element:false,generated:true,relative_path:format!("{id}.wav"),duration_ticks:duration,waveform:None});
            }
            let original=candidate.clone();
            assert!(candidate.install_caption_voice(&track,"voice".into(),&["a".into(),"b".into()]).is_err());
            assert_eq!(candidate,original);
        }
    }
    #[test]
    fn caption_timing_moves_resizes_and_rejects_overlap_transactionally() {
        let mut p=ProjectManifest::new("timing",10.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        p.apply_edit(EditOperation::AddCaption{start_ticks:1_000_000,end_ticks:3_000_000,text:"Hello world".into()}).unwrap();
        let id=p.transcripts[0].segments[0].id.clone();
        let media=p.tracks.clone();
        let old=p.transcripts[0].segments[0].words.clone();
        p.apply_edit(EditOperation::SetCaptionTiming{segment_id:id.clone(),start_ticks:4_000_000,end_ticks:6_000_000}).unwrap();
        for (a,b) in old.iter().zip(&p.transcripts[0].segments[0].words) {
            assert_eq!(b.start_ticks,a.start_ticks+3_000_000);assert_eq!(b.end_ticks,a.end_ticks+3_000_000);
        }
        p.apply_edit(EditOperation::SetCaptionTiming{segment_id:id.clone(),start_ticks:4_000_000,end_ticks:8_000_000}).unwrap();
        assert_eq!(p.transcripts[0].segments[0].words.last().unwrap().end_ticks,8_000_000);
        p.apply_edit(EditOperation::AddCaption{start_ticks:8_000_000,end_ticks:9_000_000,text:"Next".into()}).unwrap();
        let before=p.clone();
        assert!(p.apply_edit(EditOperation::UpdateCaption{transcript_id:p.transcripts[0].id.clone(),segment_id:id,
            text:"Wrong update".into(),start_ticks:7_000_000,end_ticks:9_000_000}).is_err());
        assert_eq!(p,before);assert_eq!(p.tracks,media);p.validate().unwrap();
    }
    #[test]
    fn captions_follow_original_audio_through_enhancement_and_roundtrip() {
        let mut p=ProjectManifest::new("raw",10.0,30);
        p.add_recording_track(TrackKind::Microphone,"microphone.wav");
        let original=p.assets[0].id.clone();
        let mut clean=p.assets[0].clone();clean.id="clean".into();clean.relative_path="microphone-clean.wav".into();
        p.assets.push(clean.clone());clean.id="enhanced".into();clean.relative_path="derived-audio/voice.wav".into();p.assets.push(clean);
        p.original_audio_assets.insert("clean".into(),original.clone());p.original_audio_assets.insert("enhanced".into(),"clean".into());
        p.validate().unwrap();
        let roundtrip:ProjectManifest=serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(roundtrip.original_audio_asset("enhanced").unwrap().relative_path,"microphone.wav");
        p.original_audio_assets.insert(original,"enhanced".into());assert!(p.validate().is_err());assert!(p.original_audio_asset("enhanced").is_err());
    }
    #[test]
    fn caption_corrections_keep_word_alignment() {
        let mut p=ProjectManifest::new("caption",5.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        p.apply_edit(EditOperation::AddCaption{start_ticks:1_000_000,end_ticks:3_000_000,text:"Hello world".into()}).unwrap();
        let original=p.transcripts[0].segments[0].clone();
        p.apply_edit(EditOperation::SetTranscriptSegmentText{
            transcript_id:p.transcripts[0].id.clone(),segment_id:original.id.clone(),text:"Hello corrected".into(),
        }).unwrap();
        let corrected=&p.transcripts[0].segments[0];
        assert_eq!(corrected.text(),"Hello corrected");
        for (a,b) in original.words.iter().zip(&corrected.words) {
            assert_eq!((&a.id,a.start_ticks,a.end_ticks),(&b.id,b.start_ticks,b.end_ticks));
        }
    }
    #[test]
    fn deleting_caption_in_another_lane_never_cuts_media() {
        let mut p=ProjectManifest::new("caption",5.0,30);
        p.add_recording_track(TrackKind::Screen,"screen.mp4");
        p.apply_edit(EditOperation::AddCaption{start_ticks:1_000_000,end_ticks:3_000_000,text:"Hello world".into()}).unwrap();
        let first=p.transcripts[0].clone();
        let mut other=first.clone();
        other.id="second".into();other.segments[0].id="second-segment".into();
        for word in &mut other.segments[0].words {word.id=format!("second-{}",word.id);}
        p.transcripts.push(other);
        let tracks=p.tracks.clone();
        p.apply_edit(EditOperation::RemoveCaption{segment_id:"second-segment".into()}).unwrap();
        assert_eq!(p.transcripts,vec![first]);assert_eq!(p.tracks,tracks);
        assert!(p.captions_enabled);assert_eq!(p.duration_ticks,5_000_000);p.validate().unwrap();
    }
    #[test]
    fn long_clips_are_chunked_and_retimed_without_filling_deleted_gaps() {
        let mut p = ProjectManifest::new("long", 3900., 75);
        p.add_recording_track(TrackKind::Microphone, "mic.wav");
        p.add_recording_track(TrackKind::Screen, "screen.mp4");
        let chunks = caption_chunks(&p, "track-microphone").unwrap();
        assert_eq!(chunks.len(), 156);
        assert!(chunks.windows(2).all(|pair|pair[0].end==pair[1].start));
        assert!(chunks.iter().all(|chunk|chunk.end-chunk.start<=25_000_000));
        assert_eq!(chunks.last().unwrap().end, p.duration_ticks);
        p.apply_edit(EditOperation::SetTrackSpeed {
            track_id: "track-screen".into(),
            speed_milli: 2000,
        })
        .unwrap();
        let chunks = caption_chunks(&p, "track-microphone").unwrap();
        let word = caption_word(&chunks[0], "hello".into(), 1_000_000, 2_000_000, 0).unwrap();
        assert_eq!((word.start_ticks, word.end_ticks), (500_000, 1_000_000));
        let mut c = chunks[0].clone();
        c.clip.timeline_start_ticks = 10_000_000;
        c.clip.source_start_ticks = 5_000_000;
        c.start = 5_000_000;
        c.end = 6_000_000;
        let word = caption_word(&c, "cut".into(), 5_000_000, 6_000_000, 1).unwrap();
        assert_eq!(word.start_ticks, 10_000_000);
        assert!(caption_word(&c, "bad".into(), 4_000_000, 5_000_000, 2).is_err());
    }
    #[test]
    fn captions_are_reviewable_non_destructive_and_reject_bad_alignment() {
        let word = |id, start, end, text: &str| TranscriptWord {
            id: format!("w{id}"),
            text: text.into(),
            start_ticks: start,
            end_ticks: end,
        };
        let captions = generated_captions(
            "mic".into(),
            vec![
                word(0, 0, 500_000, "Hello."),
                word(1, 700_000, 900_000, "Next"),
            ],
            1_000_000,
        )
        .unwrap();
        assert_eq!(captions.segments.len(), 2);
        assert!(captions.segments.iter().all(|s| !s.linked_media));
        assert!(generated_captions("mic".into(), vec![], 1_000_000).is_err());
        assert!(
            generated_captions(
                "mic".into(),
                vec![word(0, 0, 500, "one"), word(1, 400, 600, "overlap")],
                1_000_000
            )
            .is_err()
        );
    }
}
