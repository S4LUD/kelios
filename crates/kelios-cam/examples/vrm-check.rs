//! Local diagnostic: cargo run -p kelios-cam --example vrm-check -- <model.vrm> <output-dir>
//! Does not open a webcam, modify the source model or install art into Kelios.
use kelios_cam::avatar::{TrackingState, vrm::VrmAvatar};
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    anyhow::ensure!(
        args.len() == 3 || args.len()==4,
        "Provide model.vrm and an output directory."
    );
    let model = std::sync::Arc::new(VrmAvatar::load(std::path::Path::new(&args[1]))?);
    println!("Loaded: {} by {}", model.name, model.authors);
    let dir = std::path::Path::new(&args[2]);
    std::fs::create_dir_all(dir)?;
    let started = std::time::Instant::now();
    let mut last = Vec::new();
    let mut sequence = 0;
    for (name, eyes, mouth, rotation) in [
        ("idle", 1.0, 0.0, Some([0.0, 0.0, 0.0, 1.0])),
        ("blink", 0.0, 0.0, Some([0.0, 0.0, 0.0, 1.0])),
        ("talk", 1.0, 0.9, Some([0.0, 0.0, 0.0, 1.0])),
        ("turn", 1.0, 0.0, Some([0.3, 0.0, 0.0, 0.9539392])),
    ] {
        let mut pixels = Vec::new();
        for _ in 0..12 {
            sequence += 1;
            let now = started + std::time::Duration::from_millis(sequence * 34);
            let state = TrackingState {
                updated: Some(now),
                eyes_open: eyes,
                eye_left: eyes,
                eye_right: eyes,
                mouth_open: mouth,
                rotation,
                error: None,
            };
            pixels = model.render(&state, now)?;
        }
        anyhow::ensure!(
            pixels.chunks_exact(4).any(|p| p[3] > 0),
            "Avatar is invisible."
        );
        anyhow::ensure!(
            pixels.chunks_exact(4).any(|p| p[3] == 0),
            "Avatar background is not transparent."
        );
        if !last.is_empty() {
            anyhow::ensure!(pixels != last, "Expression did not change rendered pixels.");
        }
        last = pixels.clone();
        for p in pixels.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        image::save_buffer(
            dir.join(format!("{name}.png")),
            &pixels,
            512,
            512,
            image::ColorType::Rgba8,
        )?;
        println!("Rendered {name}");
    }
    println!("48 GPU frames in {:.2}s", started.elapsed().as_secs_f32());
    if args.len()==4 {
        use std::io::Read;
        let mut csv=String::new();std::fs::File::open(&args[3])?.take(1024*1024).read_to_string(&mut csv)?;
        let mut lines=csv.lines();let header:Vec<_>=lines.next().ok_or_else(||anyhow::anyhow!("Missing tracker CSV header"))?.split(',').collect();
        let columns:[usize;4]=["RotationQuat.X","RotationQuat.Y","RotationQuat.Z","RotationQuat.W"].map(|name|header.iter().position(|v|*v==name).expect("Missing pose column"));
        model.recenter()?;let mut pixels=Vec::new();let mut count=0;
        for line in lines.take(300){let values:Vec<_>=line.split(',').collect();if values.len()<=*columns.iter().max().unwrap(){continue;}
            let raw=columns.map(|i|values[i].parse::<f32>().expect("Invalid pose float"));sequence+=1;let now=started+std::time::Duration::from_millis(sequence*67);
            pixels=model.render(&TrackingState{updated:Some(now),eye_left:1.0,eye_right:1.0,rotation:Some(raw),..Default::default()},now)?;count+=1;
        }
        anyhow::ensure!(model.calibrated.load(std::sync::atomic::Ordering::Acquire),"Recorded tracker stream never calibrated");
        for p in pixels.chunks_exact_mut(4){p.swap(0,2);}image::save_buffer(dir.join("tracked-neutral.png"),&pixels,512,512,image::ColorType::Rgba8)?;
        println!("Replayed {count} local tracker packets after recentering");
    }
    let mut framed=None;
    for (name,zoom,vertical) in [("upper-body",100,0),("face-shoulders",160,0),("face",225,0),("framing-up",160,-20)]{
        sequence+=1;let now=started+std::time::Duration::from_millis(sequence*34);
        let pixels=model.render_framed(&TrackingState::default(),now,zoom,vertical)?;
        if let Some(previous)=framed{anyhow::ensure!(pixels!=previous,"Framing did not change avatar pixels.");}
        framed=Some(pixels.clone());let mut rgba=pixels;for p in rgba.chunks_exact_mut(4){p.swap(0,2);}
        image::save_buffer(dir.join(format!("{name}.png")),&rgba,512,512,image::ColorType::Rgba8)?;
    }
    let mut config = kelios_cam::avatar::AvatarConfig::waiting();
    config.vrm = Some(model);
    let config = std::sync::Arc::new(config);
    let mut renderer = kelios_cam::avatar::AvatarRenderer::default();
    for (width, height) in [(480, 270), (640, 360), (240, 320)] {
        sequence += 1;
        let now = started + std::time::Duration::from_millis(sequence * 34);
        let raw = kelios_cam::CamFrame {
            data: vec![255; (width * height * 4) as usize].into(),
            width,
            height,
            sequence,
        };
        let rendered = renderer
            .render(&raw, &config, now)
            .expect("Camera pipeline must produce avatar frame");
        anyhow::ensure!(
            (rendered.width, rendered.height) == (width, height),
            "VRM changed camera track dimensions."
        );
        anyhow::ensure!(
            rendered.data.len() == raw.data.len() && rendered.data != raw.data,
            "VRM must never reveal the webcam."
        );
        anyhow::ensure!(
            rendered.data.chunks_exact(4).any(|p| p[3] > 0)
                && rendered.data.chunks_exact(4).any(|p| p[3] == 0),
            "Camera pipeline lost avatar transparency."
        );
        anyhow::ensure!(
            renderer.render(&raw, &config, now).is_none(),
            "VRM render rate is unbounded."
        );
    }
    println!(
        "Camera pipeline: stable wide/portrait dimensions, alpha, render cap and no raw fallback passed"
    );
    Ok(())
}
