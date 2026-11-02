//! kelios-encode — FFmpeg-based encoder backend.
//!
//! M0 architecture: raw BGRA frames are piped into an `ffmpeg` subprocess
//! (rawvideo demuxer) which encodes to a crash-resilient MKV. On stop the
//! MKV is remuxed to MP4 with a stream copy (instant, no re-encode).
//! Encoder selection probes common Windows hardware backends before falling
//! back to software x264.

use std::{
    fs::OpenOptions,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use crossbeam_channel::Receiver;
use tracing::{info, warn};

use kelios_project::{AudioWaveform, DEFAULT_WAVEFORM_POINTS_PER_SECOND, WaveformPeak};

mod editor_analysis;
mod creator_audio;
pub use creator_audio::{decode_creator_audio,fit_caption_voice,export_voice_clip,export_audio_clip};
pub use editor_analysis::extract_analysis_audio_wav;
mod editor_annotation_export;
mod editor_caption_export;
mod editor_export;
mod editor_export_graph;
mod canvas_pattern;
pub use canvas_pattern::normalize_canvas_pattern;
#[cfg(test)]
mod canvas_follow_tests;
#[cfg(test)]
mod reels_tests;
mod editor_transition_effects;
mod editor_pointer_export;
mod editor_video_adjustments;
/// Windows creation flag that keeps the ffmpeg console window from flashing
/// over the UI (the encoder is spawned from a windowed app).
mod ffmpeg;
mod finalize;
mod model;
mod pipeline;

pub use editor_analysis::{
    ANALYSIS_VERSION, AudioLevelWindow, LocalAudioEvidence, LocalFrameEvidence,
    MAX_ANALYSIS_FRAMES, MAX_ANALYSIS_SECONDS, analyze_local_audio, extract_local_frames, extract_local_image, LocalImageEvidence,
};
pub use editor_export::{
    EditorExportControl, EditorExportQuality, EditorExportRequest, export_editor_project,
};
use ffmpeg::ffmpeg_command;
pub use ffmpeg::{MediaProbe, generate_media_thumbnail, probe_media, summarize_media_audio};
use finalize::*;
pub use model::*;
pub use pipeline::spawn_encoder;

/// Rasterizes a trusted SVG into a portable PNG for project-owned editor
/// elements. Export and WebView preview then consume the exact same pixels.
pub fn render_svg_asset(svg: &[u8], destination: &Path) -> Result<()> {
    let fonts = system_element_fonts();
    let mut options = resvg::usvg::Options::default();
    options.fontdb = fonts.clone();
    let tree =
        resvg::usvg::Tree::from_data(svg, &options).context("could not parse element SVG")?;
    let source = tree.size();
    let scale = (1024.0 / source.width().max(source.height())).min(1.0);
    let width = (source.width() * scale).round().max(1.0) as u32;
    let height = (source.height() * scale).round().max(1.0) as u32;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(width, height).context("invalid element canvas")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap
        .save_png(destination)
        .with_context(|| format!("could not render {}", destination.display()))
}

fn system_element_fonts() -> &'static std::sync::Arc<resvg::usvg::fontdb::Database> {
    static FONTS: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        let mut database = resvg::usvg::fontdb::Database::new();
        database.load_system_fonts();
        std::sync::Arc::new(database)
    })
}

pub fn system_font_families() -> Vec<String> {
    let mut names = system_element_fonts().faces().flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .filter(|name| !name.is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)).collect::<Vec<_>>();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

/// Measure glyph outlines using the same font resolver as final rendering.
/// Callers can fit text without assuming every font has Arial's proportions.
pub fn svg_text_width(svg: &[u8]) -> Result<f64> {
    let mut options = resvg::usvg::Options::default();
    options.fontdb = system_element_fonts().clone();
    let tree = resvg::usvg::Tree::from_data(svg, &options).context("could not measure element text")?;
    Ok(f64::from(tree.root().abs_bounding_box().width()))
}

/// Freeze font glyphs into vector paths, keeping editable source in the manifest.
/// The resulting SVG is independent of fonts installed on another machine.
pub fn outline_element_svg(svg: &[u8]) -> Result<(String, [u16; 4])> {
    let mut options = resvg::usvg::Options::default();
    options.fontdb = system_element_fonts().clone();
    let tree = resvg::usvg::Tree::from_data(svg, &options).context("could not outline element")?;
    let rect = tree.root().abs_stroke_bounding_box();
    let size = tree.size();
    let left = (rect.left() / size.width() * 10_000.0).floor().clamp(0.0, 9999.0) as u16;
    let top = (rect.top() / size.height() * 10_000.0).floor().clamp(0.0, 9999.0) as u16;
    let right = (rect.right() / size.width() * 10_000.0).ceil().clamp(f32::from(left)+1.0, 10_000.0) as u16;
    let bottom = (rect.bottom() / size.height() * 10_000.0).ceil().clamp(f32::from(top)+1.0, 10_000.0) as u16;
    Ok((tree.to_string(&resvg::usvg::WriteOptions::default()), [left, top, right-left, bottom-top]))
}

/// Output-size rasterization; no fixed 1024px cap for vector editor elements.
pub fn render_svg_asset_at_width(svg: &[u8], destination: &Path, width: u32) -> Result<()> {
    let options = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg, &options).context("could not parse outlined element")?;
    let scale = width.max(1) as f32 / tree.size().width();
    let height = (tree.size().height() * scale).ceil().max(1.0) as u32;
    let width = width.max(1);
    let size = resvg::tiny_skia::IntSize::from_wh(width, height).context("invalid vector export dimensions")?;
    let bytes = (width as usize).checked_mul(height as usize).and_then(|pixels| pixels.checked_mul(4)).context("vector export dimensions overflow")?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(bytes).context("not enough memory for this vector export size")?;
    pixels.resize(bytes, 0);
    let mut pixmap = resvg::tiny_skia::Pixmap::from_vec(pixels, size).context("could not allocate export element image")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    pixmap.save_png(destination).context("could not write export element image")
}

#[cfg(test)]
mod editor_export_audit_tests;
#[cfg(test)]
mod tests;
