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

mod editor_annotation_export;
mod editor_export;
mod editor_export_graph;
mod editor_pointer_export;
/// Windows creation flag that keeps the ffmpeg console window from flashing
/// over the UI (the encoder is spawned from a windowed app).
mod ffmpeg;
mod finalize;
mod model;
mod pipeline;

pub use editor_export::{
    EditorExportControl, EditorExportQuality, EditorExportRequest, export_editor_project,
};
use ffmpeg::ffmpeg_command;
pub use ffmpeg::{MediaProbe, generate_media_thumbnail, probe_media, summarize_media_audio};
use finalize::*;
pub use model::*;
pub use pipeline::spawn_encoder;

#[cfg(test)]
mod tests;
