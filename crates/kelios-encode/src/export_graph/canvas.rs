use super::*;
#[path="follow.rs"]
mod follow;
mod reels;

pub(super) struct CanvasOutputContext<'a> {
    pub project: &'a ProjectManifest,
    pub assets: &'a HashMap<String,PathBuf>,
    pub source_size: (u32,u32),
    pub fps: f64,
    pub generated: &'a Path,
    pub cancel: &'a AtomicBool,
}

pub(super) fn append_canvas_output(
    context: CanvasOutputContext<'_>, ambient: Option<&str>,
    inputs: &mut Vec<PathBuf>, graph: &mut Vec<String>, label: &mut String,
) -> Result<()> {
    let CanvasOutputContext {project,assets,source_size:(width,height),fps,generated,cancel}=context;
    if project.output_canvas.reels_enabled() {
        return reels::append(&context,inputs,graph,label);
    }
    let canvas=project.output_canvas;
    let (cw,ch)=canvas.dimensions(width,height);
    if canvas.framing.fit==kelios_project::CanvasFit::Fill {
        let (bw,bh)=canvas.content_bounds(cw,ch);
        // One common scale factor preserves aspect. Even output pixels satisfy
        // codec constraints; the final crop never changes source time or audio.
        let scale=(f64::from(bw)/f64::from(width)).max(f64::from(bh)/f64::from(height));
        let even=|value:f64|((value/2.0).ceil() as u32)*2;
        let (sw,sh)=(even(f64::from(width)*scale),even(f64::from(height)*scale));
        let x=u64::from(sw-bw)*u64::from(canvas.framing.x_percent)/100;
        let y=u64::from(sh-bh)*u64::from(canvas.framing.y_percent)/100;
        let crop=if follow::prepare_follow_commands(&context,(sw,sh),(bw,bh))? {
            format!("sendcmd=f=canvas-follow.commands,crop@canvasfollow={bw}:{bh}:{x}:{y}:exact=1")
        } else {format!("crop={bw}:{bh}:{x}:{y}:exact=1")};
        graph.push(format!("[{label}]scale={sw}:{sh}:flags=lanczos+accurate_rnd+full_chroma_int,{crop},setsar=1[canvasframed]"));
        *label="canvasframed".into();
    }
    let pattern=super::super::canvas_pattern::prepare_pattern_background(project,assets,(cw,ch),generated,cancel)?;
    let background=if let Some(path)=pattern {
        let index=inputs.len();inputs.push(path);
        graph.push(format!("[{index}:v:0]loop=loop=-1:size=1:start=0,setpts=N/{fps:.9}/TB,format=rgb24,setsar=1[canvaspattern]"));
        Some("canvaspattern")
    } else {ambient};
    if let Some(background)=background {
        graph.push(format!("[{background}][{label}]overlay=(W-w)/2:(H-h)/2:shortest=1,setsar=1[canvasout]"));
        *label="canvasout".into();
    } else if canvas.framing.fit==kelios_project::CanvasFit::Fill || (cw,ch)!=(width,height) || canvas.padding_percent!=0 {
        graph.push(format!("[{label}]pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:color=0x{:06X},setsar=1[canvasout]",canvas.background_rgb));
        *label="canvasout".into();
    }
    Ok(())
}

#[cfg(test)]
#[path = "../canvas_framing_tests.rs"]
mod tests;
