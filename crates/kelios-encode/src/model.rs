use super::*;

/// Hardware/software encoder chosen for a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    VideoToolbox,
    Nvenc,
    QuickSync,
    Amf,
    X264,
    Vp9Alpha,
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Backend::VideoToolbox => f.write_str("h264_videotoolbox"),
            Backend::Nvenc => f.write_str("h264_nvenc"),
            Backend::QuickSync => f.write_str("h264_qsv"),
            Backend::Amf => f.write_str("h264_amf"),
            Backend::X264 => f.write_str("libx264"),
            Backend::Vp9Alpha => f.write_str("libvpx-vp9"),
        }
    }
}

/// Output container chosen by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    /// Crash-safe: stream to MKV, remux to MP4 on stop (stream copy).
    Mp4,
    /// Written directly as MKV.
    Mkv,
    /// Internal camera track: VP9/WebM preserves transparency and WebView playback.
    Webm,
}

impl std::fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputFormat::Mp4 => f.write_str("mp4"),
            OutputFormat::Mkv => f.write_str("mkv"),
            OutputFormat::Webm => f.write_str("webm"),
        }
    }
}

/// Encoder/Recording configuration (dimensions = transform output size).
#[derive(Debug, Clone)]
pub struct EncodeConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Directory the recording is written to.
    pub out_dir: PathBuf,
    /// File name without extension.
    pub recording_name: String,
    /// Container the user asked for.
    pub format: OutputFormat,
    /// Raw f32le 48 kHz stereo sidecar from the audio pipeline, muxed in
    /// at finalize. `None` (or a missing/tiny file) means video-only.
    pub audio_pcm: Option<PathBuf>,
}

/// A transformed frame ready for encoding: contiguous BGRA at config size.
pub struct EncodedFrame {
    pub data: Vec<u8>,
}

/// Summary of a finished recording.
#[derive(Debug, Clone)]
pub struct RecordingOutput {
    /// The file the user asked for (MP4 or MKV).
    pub output_path: PathBuf,
    pub format: OutputFormat,
    pub frames_written: u64,
    pub backend: Backend,
    /// Actual fps the recording was made at (may differ from the request on
    /// the software-encoder fallback).
    pub fps: u32,
    pub duration_s: f64,
    /// An audio track was muxed into the file.
    pub has_audio: bool,
}

/// Handle to the encoder thread; `.join()` finalizes the recording.
pub struct EncoderHandle {
    pub result_rx: Receiver<Result<RecordingOutput>>,
    pub(super) ready_rx: Receiver<std::result::Result<(), String>>,
    pub(super) failure: Arc<std::sync::Mutex<Option<String>>>,
    pub(super) join: Option<JoinHandle<()>>,
}

impl EncoderHandle {
    /// Waits until FFmpeg has opened its input pipe and is ready for the first
    /// timeline frame. Recording clocks must not start before this succeeds.
    pub fn wait_until_ready(&self, timeout: Duration) -> Result<()> {
        match self.ready_rx.recv_timeout(timeout) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => bail!("encoder startup failed: {error}"),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                bail!(
                    "encoder did not become ready within {:.1}s",
                    timeout.as_secs_f64()
                )
            }
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                bail!("encoder stopped before reporting readiness")
            }
        }
    }

    pub fn failure(&self) -> Option<String> {
        self.failure.lock().unwrap().clone()
    }

    /// Joins the encoder thread (closes stdin, waits for ffmpeg, remuxes).
    pub fn finalize(mut self) -> Result<RecordingOutput> {
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        match self.result_rx.recv() {
            Ok(result) => result,
            Err(_) => bail!("encoder thread died without reporting a result"),
        }
    }
}

/// Probes supported hardware H.264 backends once and caches the best result.
pub fn probe_backend() -> Backend {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Backend> = OnceLock::new();
    *CACHE.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            let ok = ffmpeg_command()
                .args([
                    "-hide_banner",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=256x256:r=30:d=0.1",
                    "-frames:v",
                    "2",
                    "-c:v",
                    "h264_videotoolbox",
                    "-f",
                    "null",
                    "-",
                ])
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false);
            if ok {
                info!("encoder probe: h264_videotoolbox available");
                return Backend::VideoToolbox;
            }
        }
        for (codec, backend) in [
            ("h264_nvenc", Backend::Nvenc),
            ("h264_qsv", Backend::QuickSync),
            ("h264_amf", Backend::Amf),
        ] {
            let ok = ffmpeg_command()
                .args([
                    "-hide_banner",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=256x256:r=30:d=0.1",
                    "-frames:v",
                    "2",
                    "-c:v",
                    codec,
                    "-f",
                    "null",
                    "-",
                ])
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false);
            if ok {
                info!("encoder probe: {codec} available");
                return backend;
            }
        }
        info!("hardware H.264 unavailable, falling back to libx264");
        Backend::X264
    })
}

/// Verifies dependencies and the destination before native capture starts.
pub fn preflight(out_dir: &Path) -> Result<Backend> {
    let version = ffmpeg_command()
        .args(["-hide_banner", "-version"])
        .output()
        .context("FFmpeg is unavailable; package FFmpeg or install it on PATH")?;
    if !version.status.success() {
        bail!("FFmpeg failed its startup check");
    }
    std::fs::create_dir_all(out_dir)
        .with_context(|| format!("could not create recording directory {}", out_dir.display()))?;
    let probe = out_dir.join(format!(".kelios-write-test-{}", std::process::id()));
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .with_context(|| format!("recording directory is not writable: {}", out_dir.display()))?;
    let _ = std::fs::remove_file(&probe);
    let free = fs2::available_space(out_dir).unwrap_or(u64::MAX);
    const MIN_FREE_BYTES: u64 = 512 * 1024 * 1024;
    if free < MIN_FREE_BYTES {
        bail!("less than 512 MB is available in the recording directory");
    }
    Ok(probe_backend())
}
