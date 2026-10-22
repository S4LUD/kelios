use super::*;

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
pub struct CaptionHighlight {pub enabled:bool,pub color_rgb:u32}
impl Default for CaptionHighlight {
    fn default()->Self {Self{enabled:false,color_rgb:0xffd65a}}
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct SyncedCaptionWord {
    /// UTF-8 boundaries into CaptionSync.text; spacing/punctuation are untouched.
    pub text_start:usize,pub text_end:usize,
    pub source_start_ticks:u64,pub source_end_ticks:u64,
}
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
pub struct CaptionSync {
    #[serde(default)]
    pub outdated:bool,
    pub text:String,pub audio_clip_id:String,pub asset_id:String,pub asset_path:String,
    pub words:Vec<SyncedCaptionWord>,
}
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum CaptionSyncState {Estimated,Aligned,Outdated}

impl CaptionSync {
    pub fn valid(&self)->bool {
        if self.text.is_empty() || self.text.len()>100_000 || self.words.is_empty() || self.words.len()>10_000
            || self.audio_clip_id.len()>512 || self.asset_id.len()>512 || self.asset_path.len()>4096 {return false;}
        let mut previous_text=0;let mut previous_time=0;
        for word in &self.words {
            if word.text_start<previous_text || word.text_start>=word.text_end || word.text_end>self.text.len()
                || !self.text.is_char_boundary(word.text_start) || !self.text.is_char_boundary(word.text_end)
                || word.source_start_ticks<previous_time || word.source_start_ticks>=word.source_end_ticks {return false;}
            if !self.text[previous_text..word.text_start].trim().is_empty(){return false;}
            previous_text=word.text_end;previous_time=word.source_end_ticks;
        }
        self.text[previous_text..].trim().is_empty()
    }
}

impl ProjectManifest {
    pub fn caption_sync_state(&self,segment:&TranscriptSegment)->CaptionSyncState {
        let Some(sync)=self.caption_word_sync.get(&segment.id) else{return CaptionSyncState::Estimated;};
        if !sync.valid(){return CaptionSyncState::Outdated;}
        if sync.outdated || sync.text!=segment.text(){return CaptionSyncState::Outdated;}
        let Some(clip)=self.tracks.iter().flat_map(|track|&track.clips).find(|clip|clip.id==sync.audio_clip_id) else{return CaptionSyncState::Outdated;};
        if clip.asset_id!=sync.asset_id || !self.assets.iter().any(|asset|asset.id==sync.asset_id && asset.relative_path==sync.asset_path){return CaptionSyncState::Outdated;}
        CaptionSyncState::Aligned
    }

    /// Measured source intervals mapped through the current clip clock. Caption
    /// display bounds clip highlights, but never stretch the measured audio.
    pub fn caption_word_intervals(&self,segment:&TranscriptSegment)->Vec<(usize,usize,u64,u64)> {
        if self.caption_sync_state(segment)!=CaptionSyncState::Aligned {return Vec::new();}
        let sync=&self.caption_word_sync[&segment.id];
        let Some((track,clip))=self.tracks.iter().find_map(|track|track.clips.iter().find(|clip|clip.id==sync.audio_clip_id).map(|clip|(track,clip))) else{return Vec::new();};
        if track.muted || clip.audio.muted {return Vec::new();}
        let source_end=clip.source_start_ticks.saturating_add(clip.source_duration_ticks());
        sync.words.iter().filter_map(|word|{
            let a=word.source_start_ticks.max(clip.source_start_ticks);
            let b=word.source_end_ticks.min(source_end);
            if a>=b{return None;}
            let a=clip.timeline_start_ticks.saturating_add(clip.timeline_offset_at(a-clip.source_start_ticks)).max(segment.start_ticks);
            let b=clip.timeline_start_ticks.saturating_add(clip.timeline_offset_at(b-clip.source_start_ticks)).min(segment.end_ticks);
            (a<b).then_some((word.text_start,word.text_end,a,b))
        }).collect()
    }
    pub fn active_caption_word(&self,segment:&TranscriptSegment,ticks:u64)->Option<(usize,usize)> {
        if !self.caption_highlight.enabled{return None;}
        if ticks<segment.start_ticks || ticks>=segment.end_ticks{return None;}
        // ASS caption rendering has centisecond precision. Preview uses the
        // same clock quantization rather than an independent CSS animation.
        let clock=|value:u64|u128::from(value)*100/u128::from(self.timebase.ticks_per_second.max(1));
        self.caption_word_intervals(segment).into_iter().find(|&(_,_,start,end)|clock(start)<=clock(ticks) && clock(ticks)<clock(end)).map(|(a,b,_,_)|(a,b))
    }

    /// Attach measured words from local recognition without rewriting captions.
    /// Exact normalized word matching is intentional: omissions, hallucinations
    /// or ambiguous boundaries fail the whole operation rather than invent time.
    pub fn sync_caption_words(&mut self,track_id:&str,recognized:&[TranscriptWord])->Result<usize,String> {
        let track=self.tracks.iter().find(|track|track.id==track_id).ok_or("Audio track is unavailable.")?;
        let transcript=self.transcripts.first().ok_or("Add captions first.")?;
        if !matches!(transcript.language.as_str(),"und"|"en"|"en-US"|"en-GB") {return Err("Word sync currently supports English audio and captions only.".into());}
        if recognized.len()>100_000{return Err("Too many words to sync.".into());}
        let mut next=std::collections::BTreeMap::new();let mut count=0;
        for segment in &transcript.segments {
            let text=segment.text();
            if text.chars().any(|ch|ch.is_alphabetic()&&!ch.is_ascii()) {return Err("Word sync currently supports English audio and captions only.".into());}
            let words=recognized.iter().filter(|word|{
                let midpoint=word.start_ticks.saturating_add(word.end_ticks.saturating_sub(word.start_ticks)/2);
                segment.start_ticks<=midpoint && midpoint<segment.end_ticks
            }).collect::<Vec<_>>();
            let tokens=text.split_whitespace().collect::<Vec<_>>();
            if tokens.len()!=words.len() || words.is_empty(){return Err("Speech does not match the caption text or timing. Check the selected audio and caption length. Existing timing was kept.".into());}
            let normalize=|value:&str|value.chars().filter(|ch|ch.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            if tokens.iter().zip(&words).any(|(token,word)|normalize(token).is_empty() || normalize(token)!=normalize(&word.text)) {
                return Err("Speech does not match the caption text. Correct the text or choose the matching audio, then sync again. Existing timing was kept.".into());
            }
            let first=words[0].start_ticks;let last=words.last().unwrap().end_ticks;
            let clip=track.clips.iter().find(|clip|clip.timeline_start_ticks<=first && clip.timeline_start_ticks.saturating_add(clip.duration_ticks)>=last)
                .ok_or("A caption crosses audio clips. Split that caption at the audio boundary before syncing." )?;
            let asset=self.assets.iter().find(|asset|asset.id==clip.asset_id).ok_or("Audio source is missing.")?;
            let mut offset=0;let mut mapped=Vec::new();
            for (token,word) in tokens.iter().zip(words) {
                let begin=offset+text[offset..].find(token).ok_or("Invalid caption text.")?;
                offset=begin+token.len();
                mapped.push(SyncedCaptionWord{text_start:begin,text_end:offset,
                    source_start_ticks:clip.source_start_ticks.saturating_add(clip.source_offset_at(word.start_ticks-clip.timeline_start_ticks)),
                    source_end_ticks:clip.source_start_ticks.saturating_add(clip.source_offset_at(word.end_ticks-clip.timeline_start_ticks))});
            }
            let sync=CaptionSync{outdated:false,text,audio_clip_id:clip.id.clone(),asset_id:asset.id.clone(),asset_path:asset.relative_path.clone(),words:mapped};
            if !sync.valid(){return Err("Could not resolve word boundaries. Existing timing was kept.".into());}
            count+=sync.words.len();next.insert(segment.id.clone(),sync);
        }
        if next.is_empty(){return Err("Add captions first.".into());}
        self.caption_word_sync=next;Ok(count)
    }
}
