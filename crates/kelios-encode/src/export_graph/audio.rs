use super::*;

fn atempo_filters(mut rate: f64) -> String {
    let mut filters = String::new();
    while rate > 2.0 {
        filters.push_str(",atempo=2.0");
        rate /= 2.0;
    }
    while rate < 0.5 {
        filters.push_str(",atempo=0.5");
        rate /= 0.5;
    }
    if (rate - 1.0).abs() > 0.000_001 {
        filters.push_str(&format!(",atempo={rate:.9}"));
    }
    filters
}

// Shared by rendered exports and video stream-copy exports. Audio edits,
// sidecars, gain, fades, mute, channel layout and timeline mixing stay identical.
pub(crate) fn append_export_audio(
    project: &ProjectManifest,
    assets: &HashMap<String, PathBuf>,
    inputs: &mut Vec<PathBuf>,
    indices: &mut HashMap<String, usize>,
    graph: &mut Vec<String>,
) -> Result<Option<String>> {
    let timebase = f64::from(project.timebase.ticks_per_second.max(1));
    let mut audio = Vec::new();
    let mut audio_layouts = HashMap::new();
    for (sequence, (track, clip, asset)) in project.audio_clips().into_iter().enumerate() {
        if track.muted || clip.audio.muted {
            continue;
        }
        let input = input_for(&asset.id, assets, inputs, indices)?;
        let source_path = assets
            .get(&asset.id)
            .context("audio source is unavailable")?;
        let mono = *audio_layouts
            .entry(source_path.clone())
            .or_insert_with(|| probe_media(source_path).is_ok_and(|probe| probe.audio_mono));
        let layout = if mono {
            ",pan=stereo|c0=c0|c1=c0"
        } else {
            ",aformat=channel_layouts=stereo"
        };
        let start = clip.source_start_ticks as f64 / timebase;
        let duration = clip.duration_ticks as f64 / timebase;
        let source_duration = clip.source_duration_ticks() as f64 / timebase;
        let tempo = atempo_filters(source_duration / duration);
        let delay = clip.timeline_start_ticks.saturating_mul(1_000)
            / project.timebase.ticks_per_second.max(1) as u64;
        let gain = f64::from(clip.audio.gain_milli) / 1_000.0;
        let fade_in = clip.audio.fade_in_ticks as f64 / timebase;
        let fade_out = clip.audio.fade_out_ticks as f64 / timebase;
        let mut fades = String::new();
        if fade_in > 0.0 {
            fades.push_str(&format!(",afade=t=in:st=0:d={fade_in:.6}"));
        }
        if fade_out > 0.0 {
            fades.push_str(&format!(
                ",afade=t=out:st={:.6}:d={fade_out:.6}",
                (duration - fade_out).max(0.0)
            ));
        }
        let label = format!("audio{sequence}");
        // atempo changes sample counts. Rebuild timestamps from output sample
        // positions before fades/delay and again after padding, so compressed
        // input timestamps cannot cause the final trim to discard real sound.
        graph.push(format!("[{input}:a:0]atrim=start={start:.6}:duration={source_duration:.6},asetpts=PTS-STARTPTS{tempo},asetpts=N/SR/TB{layout},volume={gain:.4}{fades},adelay={delay}:all=1,asetpts=N/SR/TB[{label}]"));
        audio.push(format!("[{label}]"));
    }
    let audio_label = (!audio.is_empty()).then(|| {
        graph.push(format!(
            "{}amix=inputs={}:duration=longest:dropout_transition=0:normalize=0,atrim=duration={:.6}[audioout]",
            audio.join(""),
            audio.len(),
            project.duration_seconds()
        ));
        String::from("[audioout]")
    });
    Ok(audio_label)
}
