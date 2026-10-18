use super::*;

/// Integer crop commands are generated at the actual export frame rate. This
/// avoids unbounded nested expressions and never imposes a separate FPS cap.
pub(super) fn prepare_follow_commands(
    context:&CanvasOutputContext<'_>,scaled:(u32,u32),bounds:(u32,u32),
) -> Result<bool> {
    let project=context.project;
    if !project.canvas_follow_active() {return Ok(false);}
    let count=(project.duration_seconds()*context.fps).ceil();
    if !count.is_finite()||count>10_000_000.0 {bail!("Follow Activity export is too long; disable following or export a shorter range.");}
    std::fs::create_dir_all(context.generated)?;
    let mut file=BufWriter::new(std::fs::File::create(context.generated.join("canvas-follow.commands"))?);
    let mut previous=None;let mut bytes=0usize;
    for frame in 0..(count as u64).max(1) {
        if context.cancel.load(std::sync::atomic::Ordering::Relaxed) {bail!("Export cancelled");}
        let time=frame as f64/context.fps;
        let ticks=(time*f64::from(project.timebase.ticks_per_second)).round() as u64;
        let (x,y)=project.canvas_follow_position_at(ticks).unwrap_or_else(||project.manual_follow_position());
        let position=(((scaled.0-bounds.0) as f64*x).round() as u32,((scaled.1-bounds.1) as f64*y).round() as u32);
        if previous==Some(position) {continue;}
        // Schedule just before the intended frame to avoid floating-point PTS
        // rounding delaying a command by one frame at fractional frame rates.
        let line=format!("{:.9} crop@canvasfollow x {}, crop@canvasfollow y {};\n",(time-0.000_000_1).max(0.0),position.0,position.1);
        bytes+=line.len();if bytes>128*1024*1024 {bail!("Follow Activity export motion data is too large; export a shorter range.");}
        file.write_all(line.as_bytes())?;previous=Some(position);
    }
    file.flush()?;
    Ok(true)
}
