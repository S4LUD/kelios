use super::*;

/// Applied after the complete composition, including captions, transitions,
/// drawings and canvas effects. Every held frame is therefore a true snapshot.
pub(super) fn append_pauses(project:&ProjectManifest,graph:&mut Vec<String>,video:&mut String,audio:&mut Option<String>) {
    let map=project.pause_map();if map.spans.is_empty(){return;}
    let timebase=f64::from(project.timebase.ticks_per_second.max(1));
    let fps=f64::from(project.frame_rate.numerator)/f64::from(project.frame_rate.denominator);
    let base_frames=project.timeline_frame_ceiling(project.duration_ticks).max(1);
    // (first frame, exclusive last frame, optional held frame count, audio start,
    // audio end, output duration). Runs use original source clocks throughout.
    let mut pieces=Vec::new();let mut cursor=0u64;
    for span in &map.spans {
        if span.at_ticks>cursor {pieces.push((project.timeline_frame_at(cursor),if span.at_ticks==project.duration_ticks{base_frames}else{project.timeline_frame_at(span.at_ticks)},None,cursor,span.at_ticks,0));}
        let frame=project.timeline_frame_at(span.freeze_ticks).min(base_frames-1);
        pieces.push((frame,frame+1,Some(project.timeline_frame_at(span.duration_ticks).max(1)),span.at_ticks,span.at_ticks,span.duration_ticks));
        cursor=span.at_ticks;
    }
    if cursor<project.duration_ticks {pieces.push((project.timeline_frame_at(cursor),base_frames,None,cursor,project.duration_ticks,0));}
    let sources=(0..pieces.len()).map(|index|format!("[pausevsource{index}]")).collect::<String>();
    graph.push(format!("[{video}]fps={}/{},split={}{sources}",project.frame_rate.numerator,project.frame_rate.denominator,pieces.len()));
    let mut labels=Vec::new();
    for (index,&(start,end,hold,_,_,_)) in pieces.iter().enumerate() {
        let padding=hold.map_or_else(String::new,|frames|format!(",tpad=stop_mode=clone:stop={},trim=end_frame={frames}",frames-1));
        graph.push(format!("[pausevsource{index}]trim=start_frame={start}:end_frame={end},setpts=PTS-STARTPTS{padding},setpts=N/({fps:.12}*TB)[pausev{index}]"));
        labels.push(format!("[pausev{index}]"));
    }
    graph.push(format!("{}concat=n={}:v=1:a=0,setpts=N/({fps:.12}*TB)[pausedvideo]",labels.join(""),labels.len()));
    *video="pausedvideo".into();
    let Some(source)=audio.take() else{return;};
    let samples=|ticks:u64|((u128::from(ticks)*48_000+u128::from(project.timebase.ticks_per_second)/2)/u128::from(project.timebase.ticks_per_second.max(1))) as u64;
    let runs=pieces.iter().filter(|piece|piece.2.is_none()).count();
    let mut audio_sources=String::new();for index in 0..runs {audio_sources.push_str(&format!("[pauseasource{index}]"));}
    graph.push(format!("{source}aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,apad=whole_len={},atrim=end_sample={},asetpts=N/SR/TB,asplit={runs}{audio_sources}",samples(project.duration_ticks),samples(project.duration_ticks)));
    let mut run=0;let mut output_cursor=0u64;let mut labels=Vec::new();
    for (index,&(_,_,hold,start,end,duration)) in pieces.iter().enumerate() {
        let duration=if hold.is_some(){duration}else{end-start};
        let count=samples(output_cursor.saturating_add(duration))-samples(output_cursor);
        if hold.is_some() {
            graph.push(format!("anullsrc=r=48000:cl=stereo,atrim=end_sample={count},asetpts=N/SR/TB[pausea{index}]"));
        }else{
            let length=(end-start) as f64/timebase;let mut fades=String::new();
            if index>0 {fades.push_str(&format!(",afade=t=in:d={:.9}",length.min(0.003)));}
            if index+1<pieces.len(){fades.push_str(&format!(",afade=t=out:st={:.9}:d={:.9}",(length-0.003).max(0.0),length.min(0.003)));}
            graph.push(format!("[pauseasource{run}]atrim=start_sample={}:end_sample={},asetpts=N/SR/TB,apad=whole_len={count},atrim=end_sample={count}{fades}[pausea{index}]",samples(start),samples(end)));
            run+=1;
        }
        output_cursor=output_cursor.saturating_add(duration);labels.push(format!("[pausea{index}]"));
    }
    graph.push(format!("{}concat=n={}:v=0:a=1,asetpts=N/SR/TB[pausedaudio]",labels.join(""),labels.len()));
    *audio=Some("[pausedaudio]".into());
}
