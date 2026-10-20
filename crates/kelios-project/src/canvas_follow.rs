use super::*;
pub(crate) const ALGORITHM_VERSION:u32=7;
#[path="canvas_follow/motion.rs"]
mod motion;
#[cfg(test)]
#[path="canvas_follow/repair_tests.rs"]
mod repair_tests;
#[cfg(test)]
#[path="canvas_follow/interpolation_tests.rs"]
mod interpolation_tests;
#[cfg(test)]
#[path="canvas_follow/startup_tests.rs"]
mod startup_tests;

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum CanvasFollowMode { Mouse, Typing, Smart }

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasFollowSettings {
    pub mode: CanvasFollowMode,
    pub source_aspect_milli: u32,
}

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasFollowPoint {
    pub at_ticks:u64, pub x:u16, pub y:u16,
    /// Version 2 holds a continuous exponential trajectory to this target.
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub target:Option<[u16;2]>,
}

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasFollowPlan {
    pub version:u32,
    pub source_asset_id:String,
    pub settings:CanvasFollowSettings,
    #[serde(default,skip_serializing_if="is_zero")]
    pub smoothing_ticks:u64,
    pub points:Vec<CanvasFollowPoint>,
    /// Version 6 can drive selected repaired-caret segments with a linear
    /// target ramp. Entries identify the segment's left point, not frames.
    #[serde(default,skip_serializing_if="Vec::is_empty")]
    pub caret_ramp_starts:Vec<u64>,
}

impl CanvasFollowPlan {
    fn valid_ramps(&self)->bool {
        if self.caret_ramp_starts.is_empty() {return true;}
        if self.version<6||self.settings.mode==CanvasFollowMode::Mouse
            ||self.caret_ramp_starts.len()>=self.points.len()
            ||self.caret_ramp_starts.windows(2).any(|pair|pair[0]>=pair[1]) {return false;}
        self.caret_ramp_starts.iter().all(|at| {
            let Ok(index)=self.points.binary_search_by_key(at,|point|point.at_ticks) else {return false;};
            let Some(right)=self.points.get(index+1).copied() else {return false;};
            let reached=motion::position_on_segment(self.points[index],Some(right),right.at_ticks,self.smoothing_ticks,true);
            (reached.0-f64::from(right.x)).abs()<=1.0&&(reached.1-f64::from(right.y)).abs()<=1.0
        })
    }

    pub fn position_at(&self,ticks:u64)->(f64,f64) {
        if self.points.is_empty() {return (5000.0,5000.0);}
        let index=self.points.partition_point(|point|point.at_ticks<=ticks);
        let left=self.points[index.saturating_sub(1)];
        if matches!(self.version,2..=ALGORITHM_VERSION) {
            return motion::position_on_segment(left,self.points.get(index).copied(),ticks,self.smoothing_ticks,
                self.version>=6&&self.caret_ramp_starts.binary_search(&left.at_ticks).is_ok());
        }
        let right=self.points.get(index).copied().unwrap_or(left);
        let progress=if right.at_ticks>left.at_ticks {(ticks.saturating_sub(left.at_ticks) as f64/(right.at_ticks-left.at_ticks) as f64).clamp(0.0,1.0)}else{0.0};
        (f64::from(left.x)+(f64::from(right.x)-f64::from(left.x))*progress,
         f64::from(left.y)+(f64::from(right.y)-f64::from(left.y))*progress)
    }
}

impl ProjectManifest {
    /// Portrait Fill owns automatic camera motion even when Follow is Off.
    /// Turning follow off must not silently hand control back to Smart Zoom.
    pub(crate) fn canvas_owns_motion(&self)->bool {
        !self.output_canvas.reels_enabled() && self.output_canvas.aspect==OutputAspect::Portrait
            && self.output_canvas.framing.fit==CanvasFit::Fill
    }
    pub fn canvas_follow_active(&self)->bool {
        self.canvas_follow.is_some() && self.canvas_owns_motion()
    }

    pub fn canvas_follow_view_aspect(&self)->f64 {
        let padding=f64::from(self.output_canvas.padding_percent)/100.0;
        (9.0-18.0*padding)/(16.0-18.0*padding)
    }

    pub(crate) fn refresh_canvas_follow(&mut self)->Result<(),ProjectEditError> {
        if let Some(settings)=self.canvas_follow.as_ref().map(|plan|plan.settings) {
            if self.canvas_follow_supported(settings.mode) {self.set_canvas_follow(Some(settings))?;}
        }
        Ok(())
    }

    pub fn canvas_follow_supported(&self,mode:CanvasFollowMode)->bool {
        let Some(owner)=self.recording_source_asset_id.as_deref() else {return false;};
        self.tracks.iter().filter(|track|track.kind==TrackKind::Screen).flat_map(|track|&track.clips).any(|clip|clip.asset_id==owner)
            && self.interactions.iter().any(|event|match mode {
                CanvasFollowMode::Mouse=>matches!(event.kind,InteractionKind::CursorMove|InteractionKind::Click|InteractionKind::PointerDown),
                CanvasFollowMode::Typing=>matches!(event.kind,InteractionKind::CaretActivity|InteractionKind::TypingActivity),
                CanvasFollowMode::Smart=>event.kind.smart_zoom_state().is_none(),
            })
    }

    pub(crate) fn validate_canvas_follow(&self)->Result<(),ProjectValidationError> {
        let Some(plan)=self.canvas_follow.as_ref() else {return Ok(());};
        let owner=self.assets.iter().find(|asset|asset.id==plan.source_asset_id && asset.kind==AssetKind::Video);
        if !(1..=ALGORITHM_VERSION).contains(&plan.version) || (plan.version>=2 && plan.smoothing_ticks!=(u64::from(self.timebase.ticks_per_second)/4).max(1))
            || self.recording_source_asset_id.as_deref()!=Some(plan.source_asset_id.as_str())
            || owner.is_none() || !(100..=64_000).contains(&plan.settings.source_aspect_milli)
            || plan.points.is_empty() || plan.points.len()>2_000_002 || plan.points[0].at_ticks!=0
            || plan.points.iter().any(|point|point.x>10_000||point.y>10_000||point.at_ticks>owner.unwrap().duration_ticks
                || (plan.version>=2)!=point.target.is_some() || point.target.is_some_and(|target|target.iter().any(|value|*value>10_000)))
            || plan.points.windows(2).any(|pair|pair[0].at_ticks>=pair[1].at_ticks) {
            return Err(ProjectValidationError::InvalidOutputCanvas);
        }
        if !plan.valid_ramps() {
            return Err(ProjectValidationError::InvalidOutputCanvas);
        }
        Ok(())
    }

    pub(crate) fn set_canvas_follow(&mut self,settings:Option<CanvasFollowSettings>)->Result<(),ProjectEditError> {
        self.canvas_follow=match settings {
            None=>None,
            Some(settings)=>Some(generate(self,settings).ok_or(ProjectEditError::CanvasFollowUnavailable)?),
        };
        Ok(())
    }

    /// Continuous project-time framing, including speed/trim mapping and only
    /// the active original recording. Non-recorded clips keep manual framing.
    pub fn canvas_follow_position_at(&self,ticks:u64)->Option<(f64,f64)> {
        if !self.canvas_follow_active() {return None;}
        let clips=&self.tracks.iter().find(|track|track.kind==TrackKind::Screen)?.clips;
        let index=clips.partition_point(|clip|clip.timeline_start_ticks<=ticks).saturating_sub(1);
        for i in [index.saturating_sub(1),index] {
            let Some(from)=clips.get(i) else {continue;};
            let Some(to)=clips.get(i+1) else {continue;};
            let Some(effect)=from.transition_out.filter(|effect|!effect.inserted) else {continue;};
            let at=from.timeline_start_ticks.saturating_add(from.duration_ticks);
            if at!=to.timeline_start_ticks {continue;}
            let fps=f64::from(self.frame_rate.numerator)/f64::from(self.frame_rate.denominator);
            let timebase=f64::from(self.timebase.ticks_per_second);
            let frames=(effect.duration_ticks as f64/timebase*fps).round().max(1.0);
            let before=((frames/2.0).floor()/fps*timebase).round() as u64;
            let after=((frames-(frames/2.0).floor())/fps*timebase).round() as u64;
            let start=at.saturating_sub(before);let end=at.saturating_add(after);
            if ticks>=start&&ticks<end {
                let a=self.follow_clip_position(from,ticks);let b=self.follow_clip_position(to,ticks);
                if a.is_none()&&b.is_none() {return None;}
                let manual=self.manual_follow_position();let (a,b)=(a.unwrap_or(manual),b.unwrap_or(manual));
                let p=(ticks-start) as f64/(end-start).max(1) as f64;let p=p*p*(3.0-2.0*p);
                return Some((a.0+(b.0-a.0)*p,a.1+(b.1-a.1)*p));
            }
        }
        let clip=clips.get(index)?;
        (ticks>=clip.timeline_start_ticks&&ticks<clip.timeline_start_ticks.saturating_add(clip.duration_ticks))
            .then(||self.follow_clip_position(clip,ticks)).flatten()
    }

    pub fn manual_follow_position(&self)->(f64,f64) {
        (f64::from(self.output_canvas.framing.x_percent)/100.0,f64::from(self.output_canvas.framing.y_percent)/100.0)
    }

    fn follow_clip_position(&self,clip:&TimelineClip,ticks:u64)->Option<(f64,f64)> {
        let plan=self.canvas_follow.as_ref()?;
        if clip.asset_id!=plan.source_asset_id {return None;}
        let offset=ticks.saturating_sub(clip.timeline_start_ticks).min(clip.duration_ticks);
        let source=clip.source_start_ticks.saturating_add(clip.source_offset_at(offset));
        let (x,y)=plan.position_at(source);
        let aspect=f64::from(plan.settings.source_aspect_milli)/1000.0;
        let view_aspect=self.canvas_follow_view_aspect();
        let extents=((view_aspect/aspect).min(1.0),(aspect/view_aspect).min(1.0));
        let axis=|position:f64,extent:f64,translation:i32| {
            if extent>=1.0 {return 0.5;}
            let center=position/10_000.0;
            let framed=0.5+(center-0.5)*f64::from(clip.visual.scale_milli)/1000.0+f64::from(translation)/1000.0;
            ((framed-extent/2.0)/(1.0-extent)).clamp(0.0,1.0)
        };
        Some((axis(x,extents.0,clip.visual.position_x_milli),axis(y,extents.1,clip.visual.position_y_milli)))
    }
}

#[path="canvas_follow/generate.rs"]
mod generator;
use generator::generate;

fn is_zero(value:&u64)->bool {*value==0}
