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
pub use creator_audio::decode_creator_audio;
pub use editor_analysis::extract_analysis_audio_wav;
mod editor_annotation_export;
mod editor_caption_export;
mod editor_export;
mod editor_export_graph;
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
    MAX_ANALYSIS_FRAMES, MAX_ANALYSIS_SECONDS, analyze_local_audio, extract_local_frames,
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
    static FONTS: std::sync::OnceLock<std::sync::Arc<resvg::usvg::fontdb::Database>> =
        std::sync::OnceLock::new();
    let fonts = FONTS.get_or_init(|| {
        let mut database = resvg::usvg::fontdb::Database::new();
        database.load_system_fonts();
        std::sync::Arc::new(database)
    });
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

#[cfg(test)]
mod editor_export_audit_tests;
#[cfg(test)]
mod tests;
