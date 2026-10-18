use super::*;

pub(crate) fn gate_event(enabled: bool, at_ticks: u64) -> kelios_project::InteractionEvent {
    kelios_project::InteractionEvent {
        at_ticks,
        kind: if enabled { kelios_project::InteractionKind::SmartZoomEnabled }
            else { kelios_project::InteractionKind::SmartZoomDisabled },
        x:0,y:0,cursor:kelios_project::CursorAppearance::Arrow,
    }
}

impl EngineHandle {
    pub fn smart_zoom_enabled(&self) -> bool { self.smart_zoom_enabled }

    /// Session-local switch on the pause-aware media clock. Keep cursor and
    /// interaction capture running; off intervals constrain the saved plan.
    pub fn set_smart_zoom_enabled(&mut self, enabled: bool) -> Result<()> {
        record_gate(&mut self.smart_zoom_enabled,&self.interactions,enabled,
            self.clock.elapsed().as_micros().min(u128::from(u64::MAX)) as u64)
    }
}

fn record_gate(current:&mut bool,interactions:&Mutex<Vec<kelios_project::InteractionEvent>>,enabled:bool,at_ticks:u64)->Result<()> {
        if *current == enabled { return Ok(()); }
        let mut events=interactions.lock().unwrap_or_else(|error|error.into_inner());
        // Reserve headroom for controls instead of silently dropping a toggle
        // when the normal interaction sampler reaches its bounded capacity.
        if events.len()>=1_000_000 { anyhow::bail!("Smart Zoom control limit reached for this recording"); }
        events.push(gate_event(enabled,at_ticks));
        *current=enabled;
        Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gate_uses_pause_aware_media_time_without_text_or_coordinates() {
        let clock=MediaClock::new(Instant::now()-Duration::from_secs(2));
        clock.pause();
        let before=clock.elapsed().as_micros() as u64;
        let on=gate_event(true,before);
        let off=gate_event(false,clock.elapsed().as_micros() as u64);
        assert_eq!(on.at_ticks,off.at_ticks);
        assert_eq!(on.kind.smart_zoom_state(),Some(true));
        assert_eq!(off.kind.smart_zoom_state(),Some(false));
        assert_eq!((on.x,on.y),(0,0));
    }
    #[test]
    fn set_enabled_is_idempotent_and_keeps_earlier_sections() {
        let events=Mutex::new(vec![gate_event(false,0)]);
        let mut current=false;
        record_gate(&mut current,&events,false,100).unwrap();
        record_gate(&mut current,&events,true,200).unwrap();
        record_gate(&mut current,&events,true,300).unwrap();
        record_gate(&mut current,&events,false,400).unwrap();
        assert!(!current);
        let events=events.lock().unwrap();
        assert_eq!(*events,vec![gate_event(false,0),gate_event(true,200),gate_event(false,400)]);
    }
}
