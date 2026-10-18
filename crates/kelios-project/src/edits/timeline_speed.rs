use super::*;

fn scale(value:u64,numerator:u64,denominator:u64)->Result<u64,ProjectEditError> {
    u64::try_from((u128::from(value)*u128::from(numerator)+u128::from(denominator)/2)/u128::from(denominator.max(1)))
        .map_err(|_|ProjectEditError::ArithmeticOverflow)
}

impl ProjectManifest {
    pub fn whole_track_speed_milli(&self)->u16 {
        self.timeline_speed_milli.unwrap_or_else(|| {
            let mut speeds=self.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
                .flat_map(|track|&track.clips).map(|clip|clip.speed_milli);
            let speed=speeds.next().unwrap_or(1000);
            if speeds.all(|other|other==speed) {speed}else{1000}
        })
    }

    pub fn duration_at_track_speed(&self,source:u64)->Result<u64,ProjectEditError> {
        Ok(scale(source,1000,u64::from(self.whole_track_speed_milli()))?.max(1))
    }

    pub fn whole_track_speed_is_uniform(&self,speed:u16)->bool {
        self.whole_track_speed_milli()==speed && self.tracks.iter().flat_map(|track|&track.clips).all(|clip| {
            let source=u128::from(clip.source_duration_ticks())*1000;
            let timeline=u128::from(clip.duration_ticks)*u128::from(speed);
            source.abs_diff(timeline)<=1000+u128::from(speed)/2
        })
    }

    /// Resolve independent content from one pre-edit snapshot, not successive
    /// partial stretches while each main clip and transition is being changed.
    pub(super) fn retime_independent_content(&mut self,before:&Self,track_id:&str,speed:u16)->Result<(),ProjectEditError> {
        let old_track=before.tracks.iter().find(|track|track.id==track_id).ok_or(ProjectEditError::TrackNotFound)?;
        let new_track=self.tracks.iter().find(|track|track.id==track_id).ok_or(ProjectEditError::TrackNotFound)?;
        let new_clips=new_track.clips.iter().map(|clip|(clip.id.as_str(),clip)).collect::<std::collections::HashMap<_,_>>();
        let mut anchors=std::collections::BTreeMap::from([(0,0)]);
        for old in &old_track.clips {
            let new=new_clips.get(old.id.as_str()).ok_or(ProjectEditError::ClipNotFound)?;
            anchors.insert(old.timeline_start_ticks,new.timeline_start_ticks);
            anchors.insert(old.timeline_start_ticks.checked_add(old.duration_ticks).ok_or(ProjectEditError::ArithmeticOverflow)?,
                new.timeline_start_ticks.checked_add(new.duration_ticks).ok_or(ProjectEditError::ArithmeticOverflow)?);
        }
        let anchors=anchors.into_iter().collect::<Vec<_>>();
        let previous=u64::from(before.whole_track_speed_milli());
        let map=|tick:u64|->Result<u64,ProjectEditError> {
            let index=anchors.partition_point(|(at,_)|*at<=tick).saturating_sub(1);
            let (old,new)=anchors[index];
            let offset=if let Some(&(next_old,next_new))=anchors.get(index+1) {
                scale(tick-old,next_new.checked_sub(new).ok_or(ProjectEditError::ArithmeticOverflow)?,next_old-old)?
            } else {scale(tick-old,previous,u64::from(speed))?};
            new.checked_add(offset).ok_or(ProjectEditError::ArithmeticOverflow)
        };
        let originals=before.tracks.iter().filter(|track|track.kind!=TrackKind::Screen).flat_map(|track|&track.clips)
            .map(|clip|(clip.id.as_str(),clip)).collect::<std::collections::HashMap<_,_>>();
        for track in self.tracks.iter_mut().filter(|track|track.kind!=TrackKind::Screen) {
            for clip in &mut track.clips {
                let Some(old)=originals.get(clip.id.as_str()) else {continue;};
                let start=map(old.timeline_start_ticks)?;
                clip.timeline_start_ticks=start;
                // A whole-track command is an absolute source playback rate,
                // not another multiplier on a clip's previously stretched span.
                clip.duration_ticks=scale(old.source_duration_ticks(),1000,u64::from(speed))?.max(1);
                clip.source_start_ticks=old.source_start_ticks;
                clip.source_duration_ticks=Some(old.source_duration_ticks());
                if old.visual.entrance_animation!=ElementAnimation::None || old.visual.exit_animation!=ElementAnimation::None {
                    clip.visual.animation_duration_ticks=scale(old.visual.animation_duration_ticks,clip.duration_ticks,old.duration_ticks)?.max(1).min(clip.duration_ticks);
                }
                clip.audio.fade_in_ticks=scale(old.audio.fade_in_ticks,clip.duration_ticks,old.duration_ticks)?.min(clip.duration_ticks);
                clip.audio.fade_out_ticks=scale(old.audio.fade_out_ticks,clip.duration_ticks,old.duration_ticks)?.min(clip.duration_ticks-clip.audio.fade_in_ticks);
                clip.speed_milli=speed;
            }
        }
        self.transcripts=before.transcripts.clone();
        for transcript in &mut self.transcripts {
            for segment in &mut transcript.segments {
                segment.start_ticks=map(segment.start_ticks)?;
                segment.end_ticks=map(segment.end_ticks)?.max(segment.start_ticks.saturating_add(1));
                for word in &mut segment.words {
                    word.start_ticks=map(word.start_ticks)?;
                    word.end_ticks=map(word.end_ticks)?.max(word.start_ticks.saturating_add(1));
                }
            }
        }
        // These corrections and captured events belong to the original source,
        // not the edited clock. Preview/export project them through screen clips.
        self.zoom_overrides=before.zoom_overrides.clone();
        self.interactions=before.interactions.clone();
        self.auto_zoom=before.auto_zoom.clone();
        self.duration_ticks=map(before.duration_ticks)?.max(1);
        if self.recording_source_asset_id.is_none() {
            for event in &mut self.interactions {event.at_ticks=map(event.at_ticks)?;}
            if let Some(plan)=self.auto_zoom.take() {self.auto_zoom=AutoZoomPlan::generate(plan.settings,&self.interactions,self.duration_ticks);}
        }
        self.timeline_speed_milli=Some(speed);
        Ok(())
    }
}
