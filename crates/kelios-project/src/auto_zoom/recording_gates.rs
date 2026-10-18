use super::*;

/// Generate independent motion windows so lead-in, hold, and drag merging can
/// never cross a recording-time off interval. No source events are discarded.
pub(super) fn generate(
    settings: AutoZoomSettings,
    events: &[InteractionEvent],
    duration: u64,
    speed: u16,
) -> Option<AutoZoomPlan> {
    let mut enabled = settings.enabled;
    let mut start = 0;
    let mut segments = Vec::new();
    let active_settings = AutoZoomSettings { enabled: true, ..settings };
    let mut append = |start: u64, end: u64| {
        if start >= end { return; }
        let first = events.partition_point(|event| event.at_ticks < start);
        let last = events.partition_point(|event| event.at_ticks < end);
        let local: Vec<_> = events[first..last].iter()
            .filter(|event| event.kind.smart_zoom_state().is_none())
            .map(|event| InteractionEvent { at_ticks:event.at_ticks-start, ..*event }).collect();
        if let Some(plan) = AutoZoomPlan::generate_for_speed(active_settings, &local, end-start, speed) {
            for mut segment in plan.segments {
                if segment.end_ticks<=segment.start_ticks {continue;}
                // Reserve a smooth exit inside the enabled interval, including
                // toggling off during entry. Never spill motion into off time.
                if segment.end_ticks == end-start {
                    let exit=(u128::from(settings.motion.exit_duration_ticks())*1000/u128::from(speed.max(1))) as u64;
                    let ramp=exit.min((segment.end_ticks-segment.start_ticks)/2).max(1);
                    segment.hold_until_ticks=segment.hold_until_ticks.min(segment.end_ticks.saturating_sub(ramp).max(segment.start_ticks));
                    segment.enter_until_ticks=segment.enter_until_ticks.min(segment.hold_until_ticks);
                }
                segment.start_ticks += start;
                segment.enter_until_ticks += start;
                segment.hold_until_ticks += start;
                segment.end_ticks += start;
                for point in &mut segment.focus { point.at_ticks += start; }
                for point in &mut segment.framing { point.at_ticks += start; }
                segments.push(segment);
            }
        }
    };
    for event in events.iter().take_while(|event| event.at_ticks <= duration) {
        let Some(next) = event.kind.smart_zoom_state() else { continue; };
        if next == enabled { continue; }
        if enabled { append(start,event.at_ticks.saturating_sub(1)); }
        start=event.at_ticks;
        enabled=next;
    }
    if enabled { append(start,duration); }
    (!segments.is_empty()).then_some(AutoZoomPlan {
        algorithm_version:AUTO_ZOOM_ALGORITHM_VERSION,settings:active_settings,segments,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(at_ticks:u64,kind:InteractionKind)->InteractionEvent {
        InteractionEvent {at_ticks,kind,x:5000,y:5000,cursor:CursorAppearance::Arrow}
    }
    #[test]
    fn disabled_ranges_never_zoom_and_later_enable_does_not_rewrite_history() {
        let events=vec![
            event(0,InteractionKind::SmartZoomDisabled),
            event(100_000,InteractionKind::Click),
            event(1_000_000,InteractionKind::SmartZoomEnabled),
            event(1_200_000,InteractionKind::Click),
            event(2_000_000,InteractionKind::SmartZoomDisabled),
            event(2_100_000,InteractionKind::Click),
            event(3_000_000,InteractionKind::SmartZoomEnabled),
            event(3_200_000,InteractionKind::CaretActivity),
        ];
        let settings=AutoZoomSettings {enabled:false,..Default::default()};
        let plan=AutoZoomPlan::generate(settings,&events,5_000_000).unwrap();
        assert_eq!(plan.segments.len(),2);
        for at in [0,500_000,999_999,2_000_000,2_500_000,2_999_999] {
            assert_eq!(plan.transform_at(at).scale,1.0,"Disabled at {at}");
        }
        assert!(plan.transform_at(1_700_000).scale>1.0);
        assert!(plan.transform_at(3_700_000).scale>1.0);
        let encoded=serde_json::to_string(&events).unwrap();
        let decoded:Vec<InteractionEvent>=serde_json::from_str(&encoded).unwrap();
        assert_eq!(AutoZoomPlan::generate(settings,&decoded,5_000_000),Some(plan));
    }
    #[test]
    fn repeated_toggles_and_short_windows_are_safe_at_any_speed() {
        let events=[event(0,InteractionKind::SmartZoomEnabled),event(100_000,InteractionKind::Click),
            event(100_001,InteractionKind::SmartZoomDisabled),event(100_001,InteractionKind::SmartZoomDisabled),
            event(200_000,InteractionKind::SmartZoomEnabled),event(200_000,InteractionKind::SmartZoomDisabled)];
        for speed in [250,1000,4000] {
            if let Some(plan)=AutoZoomPlan::generate_for_speed(Default::default(),&events,1_000_000,speed) {
                assert!(plan.segments.iter().all(|s|s.end_ticks<=100_001));
                assert_eq!(plan.transform_at(500_000).scale,1.0);
            }
        }
    }
}
