//! Narration guides use immutable audio-source time, never caption estimates.
use super::*;

#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
pub struct StoryCue {
    pub text:String,
    pub start_ticks:u64,
    pub end_ticks:u64,
}

impl ProjectManifest {
    pub fn story_cues_for_clip(&self,clip:&TimelineClip)->Vec<StoryCue> {
        let end=clip.source_start_ticks.saturating_add(clip.source_duration_ticks());
        self.narration_guides.get(&clip.asset_id).into_iter().flatten().filter_map(|cue| {
            let start=cue.start_ticks.max(clip.source_start_ticks);
            let end=cue.end_ticks.min(end);
            if start>=end {return None;}
            let start_ticks=clip.timeline_start_ticks.saturating_add(clip.timeline_offset_at(start-clip.source_start_ticks));
            let end_ticks=clip.timeline_start_ticks.saturating_add(clip.timeline_offset_at(end-clip.source_start_ticks));
            (start_ticks<end_ticks).then(||StoryCue{text:cue.text.clone(),start_ticks,end_ticks})
        }).collect()
    }

    pub(super) fn validate_narration_guides(&self)->Result<(),ProjectValidationError> {
        if self.narration_guides.len()>5000 || self.narration_guides.values().map(Vec::len).sum::<usize>()>100_000
            || self.narration_guides.values().flatten().map(|cue|cue.text.len()).sum::<usize>()>8*1024*1024 {
            return Err(ProjectValidationError::InvalidTranscript);
        }
        for (id,cues) in &self.narration_guides {
            let Some(asset)=self.assets.iter().find(|asset|&asset.id==id && asset.kind==AssetKind::Audio) else {
                return Err(ProjectValidationError::InvalidTranscript);
            };
            let mut previous=0;
            for cue in cues {
                if cue.text.trim().is_empty() || cue.text.chars().count()>4000 || cue.text.chars().any(|c|c.is_control()&&!c.is_whitespace())
                    || cue.start_ticks<previous || cue.start_ticks>=cue.end_ticks || cue.end_ticks>asset.duration_ticks {
                    return Err(ProjectValidationError::InvalidTranscript);
                }
                previous=cue.end_ticks;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guides_follow_source_trims_moves_splits_and_speed_without_changing_the_asset() {
        let mut p=ProjectManifest::blank("story");
        p.assets.push(ProjectAsset{id:"voice-test".into(),kind:AssetKind::Audio,display_name:None,relative_path:"voice-test.wav".into(),
            duration_ticks:4_000_000,is_element:false,generated:true,waveform:None});
        p.apply_edit(EditOperation::AddAssetToTimeline{asset_id:"voice-test".into(),timeline_start_ticks:0,as_element:false}).unwrap();
        let cues=vec![StoryCue{text:"First.".into(),start_ticks:0,end_ticks:2_000_000},StoryCue{text:"Second.".into(),start_ticks:2_000_000,end_ticks:4_000_000}];
        p.narration_guides.insert("voice-test".into(),cues.clone());p.validate().unwrap();
        let mut clip=p.tracks.iter().flat_map(|t|&t.clips).find(|c|c.asset_id=="voice-test").unwrap().clone();
        clip.timeline_start_ticks=5_000_000;clip.source_start_ticks=1_000_000;clip.source_duration_ticks=Some(2_000_000);clip.duration_ticks=1_000_000;
        let mapped=p.story_cues_for_clip(&clip);
        assert_eq!((mapped[0].start_ticks,mapped[0].end_ticks),(5_000_000,5_500_000));
        assert_eq!((mapped[1].start_ticks,mapped[1].end_ticks),(5_500_000,6_000_000));
        assert_eq!(p.narration_guides["voice-test"],cues);
        let encoded=serde_json::to_vec(&p).unwrap();assert_eq!(decode_manifest(&encoded,"story").unwrap(),p);
        let mut legacy=serde_json::to_value(&p).unwrap();legacy["schema_version"]=31.into();legacy.as_object_mut().unwrap().remove("narration_guides");
        assert!(decode_manifest(&serde_json::to_vec(&legacy).unwrap(),"story").unwrap().narration_guides.is_empty());
        let mut deleted=p.clone();let id=deleted.tracks.iter().flat_map(|t|&t.clips).find(|c|c.asset_id=="voice-test").unwrap().id.clone();
        deleted.apply_edit(EditOperation::DeleteClip{clip_id:id}).unwrap();assert!(deleted.narration_guides.is_empty());
        p.narration_guides.get_mut("voice-test").unwrap()[1].start_ticks=1;
        assert!(p.validate().is_err());
    }
}
