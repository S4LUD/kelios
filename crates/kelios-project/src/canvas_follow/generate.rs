use super::*;
#[path="tracking.rs"]
mod tracking;
use tracking::AxisTracker;

pub(super) fn generate(project:&ProjectManifest,settings:CanvasFollowSettings)->Option<CanvasFollowPlan> {
    if !project.canvas_follow_supported(settings.mode)||!(100..=64_000).contains(&settings.source_aspect_milli) {return None;}
    let id=project.recording_source_asset_id.as_ref()?;
    let duration=project.assets.iter().find(|asset|&asset.id==id&&asset.kind==AssetKind::Video)?.duration_ticks;
    let tps=u64::from(project.timebase.ticks_per_second);
    let smoothing_ticks=(tps/4).max(1);
    let aspect=f64::from(settings.source_aspect_milli)/1000.0;
    let view_aspect=project.canvas_follow_view_aspect();
    let extent=[(view_aspect/aspect).min(1.0),(aspect/view_aspect).min(1.0)];
    let mut points=vec![CanvasFollowPoint {at_ticks:0,x:5000,y:5000,target:Some([5000,5000])}];
    let mut axes=[AxisTracker::new(),AxisTracker::new()];
    let (mut mouse,mut typing,mut caret)=(None::<InteractionEvent>,None::<InteractionEvent>,None::<InteractionEvent>);
    let (mut index,mut time)=(0,0u64);
    loop {
        while let Some(event)=project.interactions.get(index).copied().filter(|event|event.at_ticks<=time) {
            index+=1;
            match event.kind {
                InteractionKind::CaretActivity=>caret=Some(event),
                InteractionKind::TypingActivity=>typing=Some(event),
                InteractionKind::CursorMove|InteractionKind::Click|InteractionKind::PointerDown|InteractionKind::PointerUp=> {
                    if mouse.is_none_or(|old|old.x.abs_diff(event.x)>8||old.y.abs_diff(event.y)>8||event.kind!=InteractionKind::CursorMove) {mouse=Some(event);}
                }
                _=>{}
            }
        }
        let recent=|event:InteractionEvent|time.saturating_sub(event.at_ticks)<=tps*4/5;
        let typing_target=caret.filter(|event|recent(*event)).or(typing.filter(|event|recent(*event)))
            .or_else(||[caret,typing].into_iter().flatten().max_by_key(|event|event.at_ticks));
        let selected=match settings.mode {
            CanvasFollowMode::Mouse=>mouse,
            CanvasFollowMode::Typing=>typing_target,
            CanvasFollowMode::Smart=>typing_target.filter(|event|recent(*event))
                .or_else(||[mouse,typing_target].into_iter().flatten().max_by_key(|event|event.at_ticks)),
        };
        let last=*points.last().unwrap();
        let remaining=(-((time-last.at_ticks) as f64)/smoothing_ticks as f64).exp();
        let old_target=last.target.unwrap();
        let at=|from:u16,to:u16|(f64::from(to)+(f64::from(from)-f64::from(to))*remaining).round() as u16;
        let current=[at(last.x,old_target[0]),at(last.y,old_target[1])];
        if let Some(event)=selected {
            let pointer=matches!(event.kind,InteractionKind::CursorMove|InteractionKind::Click|InteractionKind::PointerDown|InteractionKind::PointerUp);
            for (axis,coordinate) in [event.x,event.y].into_iter().enumerate() {
                axes[axis].update(coordinate,time,tps,extent[axis],current[axis],pointer);
            }
        }
        let center=|value:f64,axis:usize|((extent[axis]/2.0+(1.0-extent[axis])*value)*10_000.0).round() as u16;
        let target=[center(axes[0].goal,0),center(axes[1].goal,1)];
        if last.target!=Some(target) {
            // Evaluate the previous saved segment exactly at the event time.
            // Quantizing only segment boundaries keeps Rust/JS seek parity.
            let point=CanvasFollowPoint {at_ticks:time,x:current[0],y:current[1],target:Some(target)};
            if last.at_ticks==time {*points.last_mut().unwrap()=point;}else{points.push(point);}
        }
        if time>=duration {break;}
        // Visit every recorded event and priority-expiry boundary, never a
        // fixed-rate grid. Idle duration does not create extra samples.
        let expiry=[caret,typing].into_iter().flatten()
            .map(|event|event.at_ticks.saturating_add(tps*4/5).saturating_add(1))
            .filter(|expiry|*expiry>time).min().unwrap_or(duration);
        let next=project.interactions.get(index).map_or(duration,|event|event.at_ticks);
        time=next.min(expiry).min(duration);
    }
    Some(CanvasFollowPlan {version:ALGORITHM_VERSION,source_asset_id:id.clone(),settings,smoothing_ticks,points})
}
