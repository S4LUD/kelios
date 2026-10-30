use super::*;

/// A project-wide hold. Clip and source timestamps are never rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelinePause {
    pub id: String,
    pub at_ticks: u64,
    pub duration_ticks: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseSpan {
    pub id: String,
    pub at_ticks: u64,
    pub freeze_ticks: u64,
    pub duration_ticks: u64,
    pub output_start_ticks: u64,
    pub output_end_ticks: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PauseMap {
    pub ticks_per_second: u32,
    pub project_duration_ticks: u64,
    pub output_duration_ticks: u64,
    pub spans: Vec<PauseSpan>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PauseSample {
    pub project_ticks: u64,
    pub hold_index: Option<usize>,
}

impl PauseMap {
    /// A seek to a pause's project position starts that pause. Earlier holds
    /// contribute elapsed output time, without changing the requested clip time.
    pub fn output_at(&self, project_ticks: u64) -> u64 {
        let project_ticks=project_ticks.min(self.project_duration_ticks);
        self.spans.iter().filter(|span|span.at_ticks<project_ticks)
            .fold(project_ticks,|time,span|time.saturating_add(span.duration_ticks))
    }
    pub fn sample(&self, output_ticks: u64) -> PauseSample {
        let mut offset=0u64;
        for (index,span) in self.spans.iter().enumerate() {
            if output_ticks<span.output_start_ticks {break;}
            if output_ticks<span.output_end_ticks {
                return PauseSample {project_ticks:span.freeze_ticks,hold_index:Some(index)};
            }
            offset=offset.saturating_add(span.duration_ticks);
        }
        PauseSample {project_ticks:output_ticks.saturating_sub(offset).min(self.project_duration_ticks),hold_index:None}
    }
}

impl ProjectManifest {
    pub fn timeline_frame_at(&self,ticks:u64)->u64 {
        let denominator=u128::from(self.timebase.ticks_per_second.max(1))*u128::from(self.frame_rate.denominator.max(1));
        ((u128::from(ticks)*u128::from(self.frame_rate.numerator.max(1))+denominator/2)/denominator).min(u128::from(u64::MAX)) as u64
    }
    pub fn timeline_frame_ticks(&self,frame:u64)->u64 {
        let denominator=u128::from(self.frame_rate.numerator.max(1));
        ((u128::from(frame)*u128::from(self.timebase.ticks_per_second.max(1))*u128::from(self.frame_rate.denominator.max(1))+denominator/2)/denominator).min(u128::from(u64::MAX)) as u64
    }
    pub fn timeline_frame_ceiling(&self,ticks:u64)->u64 {
        let denominator=u128::from(self.timebase.ticks_per_second.max(1))*u128::from(self.frame_rate.denominator.max(1));
        (u128::from(ticks)*u128::from(self.frame_rate.numerator.max(1))).div_ceil(denominator).min(u128::from(u64::MAX)) as u64
    }
    pub fn pause_map(&self)->PauseMap {
        let mut map=PauseMap {ticks_per_second:self.timebase.ticks_per_second.max(1),project_duration_ticks:self.duration_ticks,
            output_duration_ticks:self.duration_ticks,spans:Vec::with_capacity(self.timeline_pauses.len())};
        let mut held_frames=0u64;
        for pause in &self.timeline_pauses {
            // At a cut/end, retain the outgoing composed frame. Otherwise hold
            // the frame selected by the user, including all timed overlays.
            let outgoing=pause.at_ticks==self.duration_ticks || self.tracks.iter().filter(|track|track.kind==TrackKind::Screen)
                .flat_map(|track|&track.clips).any(|clip|clip.timeline_start_ticks==pause.at_ticks&&pause.at_ticks>0);
            let frame=if pause.at_ticks==self.duration_ticks {self.timeline_frame_ceiling(pause.at_ticks)}else{self.timeline_frame_at(pause.at_ticks)};
            let freeze_ticks=if outgoing {self.timeline_frame_ticks(frame.saturating_sub(1))}else{pause.at_ticks};
            let start=pause.at_ticks.saturating_add(self.timeline_frame_ticks(held_frames));
            held_frames=held_frames.saturating_add(self.timeline_frame_at(pause.duration_ticks));
            let end=pause.at_ticks.saturating_add(self.timeline_frame_ticks(held_frames));
            map.spans.push(PauseSpan {id:pause.id.clone(),at_ticks:pause.at_ticks,freeze_ticks,
                duration_ticks:end.saturating_sub(start),output_start_ticks:start,output_end_ticks:end});
        }
        map.output_duration_ticks=self.duration_ticks.saturating_add(self.timeline_frame_ticks(held_frames));map
    }
    pub fn output_duration_seconds(&self)->f64 {
        let frames=self.timeline_pauses.iter().fold(0u64,|frames,pause|frames.saturating_add(self.timeline_frame_at(pause.duration_ticks)));
        self.duration_ticks.saturating_add(self.timeline_frame_ticks(frames)) as f64/f64::from(self.timebase.ticks_per_second.max(1))
    }
    pub(super) fn validate_timeline_pauses(&self)->Result<(),ProjectValidationError> {
        let mut ids=HashSet::new();let mut previous=None;let mut duration=self.duration_ticks;
        if self.timeline_pauses.len()>512 {return Err(ProjectValidationError::InvalidTimelinePause);}
        for pause in &self.timeline_pauses {
            if pause.id.is_empty()||pause.id.len()>128||!ids.insert(&pause.id)||pause.duration_ticks==0
                ||pause.at_ticks>self.duration_ticks||previous.is_some_and(|at|at>=pause.at_ticks)
                ||self.timeline_frame_ticks(self.timeline_frame_at(pause.duration_ticks))!=pause.duration_ticks
                ||(pause.at_ticks!=self.duration_ticks&&self.timeline_frame_ticks(self.timeline_frame_at(pause.at_ticks))!=pause.at_ticks) {
                return Err(ProjectValidationError::InvalidTimelinePause);
            }
            duration=duration.checked_add(pause.duration_ticks).ok_or(ProjectValidationError::InvalidTimelinePause)?;
            previous=Some(pause.at_ticks);
        }
        Ok(())
    }
    pub(super) fn set_timeline_pause(&mut self,mut pause:TimelinePause)->Result<(),ProjectEditError> {
        let owned_tail=self.timeline_content_end_ticks().is_some_and(|end|end<self.duration_ticks)
            &&self.timeline_pauses.iter().any(|existing|existing.at_ticks==self.duration_ticks);
        if pause.duration_ticks==0||pause.at_ticks>self.duration_ticks {return Err(ProjectEditError::EditOutsideBounds);}
        if pause.at_ticks!=self.duration_ticks {pause.at_ticks=self.timeline_frame_ticks(self.timeline_frame_at(pause.at_ticks)).min(self.duration_ticks);}
        pause.duration_ticks=self.timeline_frame_ticks(self.timeline_frame_at(pause.duration_ticks).max(1));
        if self.timeline_pauses.iter().any(|existing|existing.id!=pause.id&&existing.at_ticks==pause.at_ticks) {
            return Err(ProjectEditError::InvalidResult(ProjectValidationError::InvalidTimelinePause));
        }
        if let Some(existing)=self.timeline_pauses.iter_mut().find(|existing|existing.id==pause.id) {*existing=pause;}
        else {self.timeline_pauses.push(pause);}
        self.timeline_pauses.sort_by_key(|pause|pause.at_ticks);
        if owned_tail {self.refresh_edited_duration()?;}
        Ok(())
    }
}
