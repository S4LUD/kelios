/// Center effects on the existing edit boundary. The active clip keeps moving;
/// only the other side's unavailable trim handle is edge-extended. Equal
/// padding/xfade overlap cancels out: no inserted time, audio ripple, or full
/// preview freeze. No source frames outside retained trims are read.
pub(super) fn transition_overlap(ticks: u64, timebase: f64, fps: f64) -> (f64, f64) {
    let frames = (ticks as f64 / timebase * fps).round().max(1.0) as u64;
    let before = frames / 2;
    (before as f64 / fps, (frames - before) as f64 / fps)
}

/// Update both Gaussian axes on output-frame boundaries. The dense filter is
/// bypassed outside Blur intervals; no sparse source sampling or frame freezes.
fn smooth_blur_filter(screen:&kelios_project::ProjectTrack,timebase:f64,fps:f64,width:u32,height:u32)->Option<String> {
    let mut commands=std::collections::BTreeMap::new();let mut intervals=Vec::new();
    let maximum=(f64::from(width.min(height))*0.025).min(1024.0);
    for clip in &screen.clips {
        let Some(effect)=clip.transition_out.filter(|effect|effect.kind==kelios_project::TransitionKind::Blur) else {continue;};
        let (before,after)=transition_overlap(effect.duration_ticks,timebase,fps);
        let start=(clip.timeline_start_ticks.saturating_add(clip.duration_ticks)) as f64/timebase
            - if effect.inserted {0.0}else{before};
        let duration=if effect.inserted {effect.duration_ticks as f64/timebase}else{before+after};
        let end=start+duration;
        intervals.push(format!("between(t,{start:.9},{end:.9})"));
        let first=(start*fps).floor().max(0.0) as u64;let last=(end*fps).ceil() as u64;
        // Extremely long effects need no more than 8192 subpixel sigma steps.
        let step=last.saturating_sub(first).div_ceil(8192).max(1) as usize;
        for frame in (first..=last).step_by(step) {
            let q=((frame as f64/fps-start)/duration).clamp(0.0,1.0);let p=1.0-q;
            commands.insert(frame,maximum*16.0*q*q*p*p);
        }
        commands.insert(last,0.0);
    }
    if commands.is_empty() {return None;}
    let commands=commands.into_iter().map(|(frame,sigma)| {
        // Joined streams use AVTB; dispatch before its microsecond rounding.
        let at=(frame as f64/fps-0.000_001).max(0.0);
        format!("{at:.9} gblur@kelios_transition_blur sigma {sigma:.9},gblur@kelios_transition_blur sigmaV {sigma:.9}")
    }).collect::<Vec<_>>().join(";");
    Some(format!("sendcmd=c='{commands}',gblur@kelios_transition_blur=sigma=0:sigmaV=0:steps=6:enable='{}'",intervals.join("+")))
}

pub(super) fn append_screen_transitions(
    screen: &kelios_project::ProjectTrack,
    timebase: f64,
    fps: f64,
    videos: &[String],
    graph: &mut Vec<String>,
    output: &str,
    width: u32, height: u32, background: u32,
) {
    let mut prepared = Vec::new();
    for (index, clip) in screen.clips.iter().enumerate() {
        let before = index
            .checked_sub(1)
            .and_then(|previous| screen.clips[previous].transition_out)
            .map_or(0.0, |transition| {
                if transition.inserted {
                    transition.duration_ticks as f64 / timebase
                } else {
                    transition_overlap(transition.duration_ticks, timebase, fps).0
                }
            });
        let after = clip.transition_out.map_or(0.0, |transition| {
            if transition.inserted {
                transition.duration_ticks as f64 / timebase
            } else {
                transition_overlap(transition.duration_ticks, timebase, fps).1
            }
        });
        let label = format!("transitionclip{index}");
        graph.push(format!("{}format=gbrp,tpad=start_mode=clone:start_duration={before:.9}:stop_mode=clone:stop_duration={after:.9},settb=AVTB,setpts=PTS-STARTPTS[{label}]",videos[index]));
        prepared.push(label);
    }
    let mut current = prepared[0].clone();
    let mut boundary = screen.clips[0].timeline_start_ticks as f64 / timebase;
    if boundary > 0.0 {
        graph.push(format!("color=c=0x{background:06X}:s={width}x{height}:r={fps:.9}:d={boundary:.9},format=gbrp,settb=AVTB[leadinggap]"));
        graph.push(format!("[leadinggap][{current}]concat=n=2:v=1:a=0[leadingjoin]"));
        current = "leadingjoin".into();
    }
    boundary += screen.clips[0].duration_ticks as f64 / timebase;
    for index in 1..prepared.len() {
        let next = format!("transitionjoin{index}");
        if let Some(transition) = screen.clips[index - 1].transition_out {
            // Integral frame padding and overlap prevent cumulative duration
            // drift for odd-frame and sub-frame transition requests.
            let (before, after) = transition_overlap(transition.duration_ticks, timebase, fps);
            let duration = if transition.inserted {
                transition.duration_ticks as f64 / timebase
            } else {
                before + after
            };
            let expression = crate::editor_transition_effects::expression(transition.kind);
            graph.push(format!("[{current}][{}]xfade=transition=custom:expr='{expression}':duration={duration:.9}:offset={:.9}[{next}]",prepared[index],if transition.inserted {boundary} else {boundary-before}));
            if transition.inserted {
                boundary += duration;
            }
        } else {
            let gap = screen.clips[index].timeline_start_ticks as f64 / timebase - boundary;
            if gap > 0.000_000_1 {
                graph.push(format!("color=c=0x{background:06X}:s={width}x{height}:r={fps:.9}:d={gap:.9},format=gbrp,settb=AVTB[gap{index}]"));
                graph.push(format!("[{current}][gap{index}]concat=n=2:v=1:a=0[gapjoin{index}]"));
                current = format!("gapjoin{index}");
                boundary += gap;
            }
            graph.push(format!(
                "[{current}][{}]concat=n=2:v=1:a=0[{next}]",
                prepared[index]
            ));
        }
        boundary += screen.clips[index].duration_ticks as f64 / timebase;
        current = next;
    }
    let blur=smooth_blur_filter(screen,timebase,fps,width,height).map(|filter|format!("{filter},")).unwrap_or_default();
    graph.push(format!("[{current}]{blur}format=yuv420p[{output}]"));
}
