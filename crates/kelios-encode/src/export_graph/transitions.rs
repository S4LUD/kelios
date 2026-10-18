/// Center effects on the existing edit boundary. The active clip keeps moving;
/// only the other side's unavailable trim handle is edge-extended. Equal
/// padding/xfade overlap cancels out: no inserted time, audio ripple, or full
/// preview freeze. No source frames outside retained trims are read.
pub(super) fn transition_overlap(ticks: u64, timebase: f64, fps: f64) -> (f64, f64) {
    let frames = (ticks as f64 / timebase * fps).round().max(1.0) as u64;
    let before = frames / 2;
    (before as f64 / fps, (frames - before) as f64 / fps)
}

pub(super) fn append_screen_transitions(
    screen: &kelios_project::ProjectTrack,
    timebase: f64,
    fps: f64,
    videos: &[String],
    graph: &mut Vec<String>,
    output: &str,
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
    let mut boundary = screen.clips[0].duration_ticks as f64 / timebase;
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
            graph.push(format!(
                "[{current}][{}]concat=n=2:v=1:a=0[{next}]",
                prepared[index]
            ));
        }
        boundary += screen.clips[index].duration_ticks as f64 / timebase;
        current = next;
    }
    graph.push(format!("[{current}]format=yuv420p[{output}]"));
}
