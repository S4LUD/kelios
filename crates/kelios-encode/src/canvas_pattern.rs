use super::*;
use kelios_project::{CanvasBackgroundMode, ProjectManifest};

/// Decode one bounded still into an immutable square PNG. Letterboxing is
/// transparent, not stretched, and animation is deliberately reduced to a still.
pub fn normalize_canvas_pattern(source: &Path, destination: &Path) -> Result<()> {
    if destination.exists() { bail!("Pattern destination already exists; create a new owned version."); }
    let metadata = std::fs::metadata(source).context("could not inspect logo image")?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 {
        bail!("Choose an image smaller than 16 MB.");
    }
    let mut header=[0u8;12];
    let count=std::fs::File::open(source)?.read(&mut header)?;
    let supported = count >= 8 && &header[..8] == b"\x89PNG\r\n\x1a\n"
        || count >= 3 && header[..3] == [0xff,0xd8,0xff]
        || count >= 12 && &header[..4] == b"RIFF" && &header[8..12] == b"WEBP"
        || count >= 2 && &header[..2] == b"BM";
    if !supported { bail!("Choose a PNG, JPG, WebP, or BMP image, not a renamed video or playlist."); }
    let probe = probe_media(source)?;
    let (width, height) = (probe.width.unwrap_or(0), probe.height.unwrap_or(0));
    if !(16..=4096).contains(&width) || !(16..=4096).contains(&height) {
        bail!("Logo images must be between 16 and 4096 pixels per side. A square 512 × 512 image is recommended.");
    }
    let output = ffmpeg_command().args(["-v", "error", "-nostdin", "-n", "-i"])
        .arg(source).args(["-frames:v", "1", "-vf",
            "format=rgba,scale=512:512:force_original_aspect_ratio=decrease:flags=lanczos,pad=512:512:(ow-iw)/2:(oh-ih)/2:color=black@0,setsar=1"])
        .arg(destination).output().context("could not decode logo image")?;
    if !output.status.success() {
        bail!("Could not decode the selected logo image: {}", String::from_utf8_lossy(&output.stderr));
    }
    Ok(())
}

/// Render once per export, not once per video frame. Preview uses the same
/// integer geometry and grid origin, with alpha over the chosen base color.
pub(super) fn prepare_pattern_background(
    project: &ProjectManifest, assets: &std::collections::HashMap<String, PathBuf>,
    size: (u32, u32), generated: &Path, cancel: &std::sync::atomic::AtomicBool,
) -> Result<Option<PathBuf>> {
    if project.output_canvas.ambient.mode != CanvasBackgroundMode::ImagePattern { return Ok(None); }
    let settings = project.canvas_pattern.as_ref().context("Canvas pattern image is missing")?;
    let path = assets.get(&settings.asset_id).context("Canvas pattern asset could not be resolved")?;
    let mut bytes = Vec::new();
    std::fs::File::open(path).context("Canvas pattern image is missing or unreadable")?
        .take(16 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    // Bound decoding before allocating: project imports always normalize to 512.
    if bytes.len() > 16 * 1024 * 1024 || bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n"
        || u32::from_be_bytes(bytes[16..20].try_into().unwrap()) != 512
        || u32::from_be_bytes(bytes[20..24].try_into().unwrap()) != 512 {
        bail!("Canvas pattern must be a normalized 512 × 512 PNG; import the logo again.");
    }
    let logo = tiny_skia::Pixmap::decode_png(&bytes).context("Canvas pattern PNG is corrupt")?;
    let (width, height) = size;
    if u64::from(width) * u64::from(height) > 64 * 1024 * 1024 { bail!("Canvas pattern output is too large"); }
    let mut image = tiny_skia::Pixmap::new(width, height).context("Canvas pattern output is too large")?;
    let rgb = project.output_canvas.background_rgb;
    image.fill(tiny_skia::Color::from_rgba8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255));
    let (side, cell) = settings.tile_geometry(width, height);
    let inset = (cell - side) / 2;
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    for y in (0..height).step_by(cell as usize) {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) { bail!("Export cancelled"); }
        for x in (0..width).step_by(cell as usize) {
            let transform = tiny_skia::Transform::from_scale(side as f32 / 512.0, side as f32 / 512.0)
                .post_translate((x + inset) as f32, (y + inset) as f32);
            image.draw_pixmap(0, 0, logo.as_ref(), &paint, transform, None);
        }
    }
    std::fs::create_dir_all(generated)?;
    let destination = generated.join("canvas-pattern-background.png");
    image.save_png(&destination).context("Could not prepare canvas pattern background")?;
    Ok(Some(destination))
}

#[cfg(test)]
#[path = "canvas_pattern_tests.rs"]
mod tests;
