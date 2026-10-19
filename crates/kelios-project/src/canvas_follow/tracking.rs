/// One axis of the recorded camera. State is used only while building the
/// deterministic source-time plan; playback itself remains stateless.
pub(super) struct AxisTracker {
    pub goal:f64,
    tracking:bool,
    last_motion:Option<u64>,
    last_position:Option<u16>,
    direction:i32,
    turn_anchor:u16,
    was_pointer:bool,
}

impl AxisTracker {
    pub fn new()->Self {
        Self {goal:0.5,tracking:false,last_motion:None,last_position:None,direction:0,turn_anchor:5000,was_pointer:false}
    }

    // Rejected anchor geometry is still keyboard activity. Keep an established
    // caret track active without changing its position, direction or target.
    pub fn retain_typing_motion(&mut self,time:u64) {
        if self.tracking&&!self.was_pointer {self.last_motion=Some(time);}
    }

    pub fn update(&mut self,coordinate:u16,time:u64,tps:u64,extent:f64,current:u16,pointer:bool) {
        if extent>=1.0 {return;}
        let old=self.last_position.unwrap_or(coordinate);
        if self.last_position.is_some()&&old.abs_diff(coordinate)<=8 {return;}
        let idle=self.last_motion.is_none_or(|last|time.saturating_sub(last)>tps/3);
        // A reversal can leave the pointer off-center. Compare idle jitter to
        // its last position, not that deliberately offset camera center.
        if idle&&self.tracking&&old.abs_diff(coordinate)<=((extent*300.0).round() as u16).max(8) {return;}
        if idle {self.tracking=false;}
        let position=f64::from(coordinate)/10_000.0;
        let left=(1.0-extent)*self.goal;
        if self.tracking||position<left+extent*0.2||position>left+extent*0.8 {
            let delta=i32::from(coordinate)-i32::from(old);
            if self.tracking&&pointer&&self.was_pointer {
                let reverse=self.direction!=0&&delta.signum()!=self.direction;
                // Require real reversal movement, not a one-pixel wobble.
                // Accumulate from the turn anchor so slow reversals still work.
                if !reverse {
                    self.goal=(self.goal+f64::from(delta)/10_000.0/(1.0-extent)).clamp(0.0,1.0);
                    self.direction=delta.signum();self.turn_anchor=coordinate;
                }else if self.turn_anchor.abs_diff(coordinate)>((extent*100.0).round() as u16).max(8) {
                    let reversed_delta=i32::from(coordinate)-i32::from(self.turn_anchor);
                    // Cancel unfinished travel toward the old target. Start
                    // the new direction from the current crop, without a snap.
                    self.goal=((f64::from(current)/10_000.0-extent*0.5+f64::from(reversed_delta)/10_000.0)/(1.0-extent)).clamp(0.0,1.0);
                    self.direction=reversed_delta.signum();self.turn_anchor=coordinate;
                }
            }else{
                self.goal=((position-extent*0.5)/(1.0-extent)).clamp(0.0,1.0);
                self.direction=delta.signum();self.turn_anchor=coordinate;
            }
            self.tracking=true;
        }
        self.last_position=Some(coordinate);self.last_motion=Some(time);self.was_pointer=pointer;
    }
}
