//! kelios-encode — FFmpeg-based encoder backend.
//!
//! M0 architecture: raw BGRA frames are piped into an `ffmpeg` subprocess
//! (rawvideo demuxer) which encodes to a crash-resilient MKV. On stop the
//! MKV is remuxed to MP4 with a stream copy (instant, no re-encode).
//! Encoder selection probes NVENC first and falls back to software x264.

use std::{
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command, Stdio},
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use crossbeam_channel::Receiver;
use tracing::{info, warn};

/// Windows creation flag that keeps the ffmpeg console window from flashing
/// over the UI (the encoder is spawned from a windowed app).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `ffmpeg` preconfigured to run silently in the background.
fn ffmpeg_command() -> Command {
    let mut cmd = Command::new("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Hardware/software encoder chosen for a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Nvenc,
    X264,
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Backend::Nvenc => f.write_str("h264_nvenc"),
            Backend::X264 => f.write_str("libx264"),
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
}

impl std::fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputFormat::Mp4 => f.write_str("mp4"),
            OutputFormat::Mkv => f.write_str("mkv"),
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
}

/// Handle to the encoder thread; `.join()` finalizes the recording.
pub struct EncoderHandle {
    pub result_rx: Receiver<Result<RecordingOutput>>,
    join: Option<JoinHandle<()>>,
}

impl EncoderHandle {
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

/// Probes NVENC availability once and caches the result.
pub fn probe_backend() -> Backend {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Backend> = OnceLock::new();
    *CACHE.get_or_init(|| {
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
                "h264_nvenc",
                "-f",
                "null",
                "-",
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if ok {
            info!("encoder probe: h264_nvenc available");
            Backend::Nvenc
        } else {
            info!("encoder probe: h264_nvenc unavailable, falling back to libx264");
            Backend::X264
        }
    })
}

/// Spawns the encoder thread. The recording is finalized when the frame
/// channel closes (all senders dropped) or the thread receives an invalid
/// frame; results are delivered through the returned handle.
pub fn spawn_encoder(config: EncodeConfig, rx: Receiver<EncodedFrame>) -> EncoderHandle {
    let (result_tx, result_rx) = crossbeam_channel::bounded(1);
    let join = thread::Builder::new()
        .name("kelios-encode".into())
        .spawn(move || {
            let result = run_encoder(&config, rx);
            let _ = result_tx.send(result);
        })
        .expect("failed to spawn encoder thread");
    EncoderHandle { result_rx, join: Some(join) }
}

fn run_encoder(config: &EncodeConfig, rx: Receiver<EncodedFrame>) -> Result<RecordingOutput> {
    std::fs::create_dir_all(&config.out_dir)
        .with_context(|| format!("create_dir_all {}", config.out_dir.display()))?;
    let mkv_path = config.out_dir.join(format!("{}.mkv", config.recording_name));
    let mp4_path = config.out_dir.join(format!("{}.mp4", config.recording_name));
    let backend = probe_backend();

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-v".into(),
        "warning".into(),
        "-y".into(),
        "-f".into(),
        "rawvideo".into(),
        "-pixel_format".into(),
        "bgra".into(),
        "-video_size".into(),
        format!("{}x{}", config.width, config.height),
        "-framerate".into(),
        config.fps.to_string(),
        "-i".into(),
        "pipe:0".into(),
    ];
    match backend {
        Backend::Nvenc => {
            args.extend([
                "-c:v".into(),
                "h264_nvenc".into(),
                "-preset".into(),
                "p4".into(),
                "-rc".into(),
                "vbr".into(),
                "-cq".into(),
                "24".into(),
                "-b:v".into(),
                "0".into(),
                "-maxrate".into(),
                "40M".into(),
                "-bufsize".into(),
                "80M".into(),
            ]);
        }
        Backend::X264 => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "ultrafast".into(),
                "-crf".into(),
                "26".into(),
            ]);
            // Software fallback caps to 720p (plan §3.2 rule 2).
            if config.height > 720 {
                args.extend(["-vf".into(), "scale=-2:720".into()]);
            }
        }
    }
    args.extend(["-pix_fmt".into(), "yuv420p".into()]);
    args.extend(["-g".into(), (config.fps * 2).to_string()]);
    args.push(mkv_path.to_string_lossy().into_owned());

    info!("spawning ffmpeg ({}): {}x{} @{}fps", backend, config.width, config.height, config.fps);
    let mut child = ffmpeg_command()
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("failed to spawn ffmpeg (is it on PATH?)")?;
    let mut stdin: BufWriter<ChildStdin> =
        BufWriter::with_capacity(8 * 1024 * 1024, child.stdin.take().context("no stdin")?);
    // Drain stderr on a helper thread so a full pipe can never deadlock the
    // encoder; the tail is kept for failure diagnostics.
    let stderr_tail: Arc<std::sync::Mutex<Vec<u8>>> = drain_stderr(child.stderr.take());

    let expected = (config.width * config.height * 4) as usize;
    let mut frames_written: u64 = 0;
    let started = Instant::now();

    for frame in rx {
        if frame.data.len() != expected {
            let err = child.wait();
            warn!(
                "frame size mismatch: got {} bytes, expected {expected} (ffmpeg exited: {err:?})",
                frame.data.len()
            );
            bail!("frame size mismatch fed to encoder");
        }
        if let Err(err) = stdin.write_all(&frame.data) {
            let stderr = stderr_text(&stderr_tail);
            bail!("ffmpeg stdin write failed: {err} — {stderr}");
        }
        frames_written += 1;
    }

    // Channel closed → finalize the MKV.
    if let Err(err) = stdin.flush() {
        let _ = child.kill();
        bail!("ffmpeg stdin flush failed: {err}");
    }
    drop(stdin);
    let status = child.wait().context("failed to wait for ffmpeg")?;
    if !status.success() {
        let stderr = stderr_text(&stderr_tail);
        bail!("ffmpeg encode failed ({status}): {stderr}");
    }
    info!(
        "MKV finalized: {} frames in {:.1}s ({})",
        frames_written,
        started.elapsed().as_secs_f64(),
        mkv_path.display()
    );

    // Finalize into the container the user asked for; the reported format
    // must always match the file actually on disk.
    let (output_path, saved_as) = match config.format {
        // MP4 was requested: remux MKV → MP4 with a stream copy (instant,
        // no re-encode) and drop the intermediate MKV. If the remux cannot
        // run, deliver the finished MKV instead of erroring out with no
        // usable video at all.
        OutputFormat::Mp4 => {
            let remux = ffmpeg_command()
                .args(["-hide_banner", "-v", "warning", "-y", "-i"])
                .arg(&mkv_path)
                .args(["-c", "copy", "-movflags", "+faststart"])
                .arg(&mp4_path)
                .output();
            match remux {
                Ok(remux) if remux.status.success() => {
                    remove_intermediate(&mkv_path);
                    info!("MP4 remuxed: {}", mp4_path.display());
                    (mp4_path, OutputFormat::Mp4)
                }
                Ok(remux) => {
                    warn!(
                        "MP4 remux failed ({}), keeping the recording as MKV: {}",
                        String::from_utf8_lossy(&remux.stderr).trim(),
                        mkv_path.display()
                    );
                    (mkv_path, OutputFormat::Mkv)
                }
                Err(err) => {
                    warn!(
                        "failed to spawn ffmpeg for remux ({err}), keeping the recording as MKV: {}",
                        mkv_path.display()
                    );
                    (mkv_path, OutputFormat::Mkv)
                }
            }
        }
        OutputFormat::Mkv => (mkv_path, OutputFormat::Mkv),
    };

    Ok(RecordingOutput {
        output_path,
        format: saved_as,
        frames_written,
        backend,
        fps: config.fps,
        duration_s: frames_written as f64 / config.fps as f64,
    })
}

/// Deletes the intermediate MKV after a successful MP4 remux. Windows can
/// keep the file briefly locked (antivirus/indexer) right after ffmpeg
/// exits, so retry a few times before giving up — a leftover intermediate
/// must never silently linger next to the final video.
fn remove_intermediate(mkv_path: &Path) {
    for attempt in 0..5 {
        match std::fs::remove_file(mkv_path) {
            Ok(()) => return,
            Err(err) => {
                if attempt == 4 {
                    warn!(
                        "could not remove intermediate {}: {err} — remove it manually",
                        mkv_path.display()
                    );
                } else {
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
    }
}

/// Spawns a thread that drains ffmpeg's stderr into a capped shared buffer
/// so the OS pipe never fills up and deadlocks the encoder process.
fn drain_stderr(stderr: Option<std::process::ChildStderr>) -> Arc<std::sync::Mutex<Vec<u8>>> {
    let tail: Arc<std::sync::Mutex<Vec<u8>>> = Arc::new(std::sync::Mutex::new(Vec::new()));
    if let Some(mut pipe) = stderr {
        let sink = Arc::clone(&tail);
        thread::spawn(move || {
            use std::io::Read;
            let mut buf = [0u8; 4096];
            loop {
                match pipe.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let mut dst = sink.lock().unwrap();
                        // Keep only the most recent 16 KB.
                        let new_len = (dst.len() + n).min(16 * 1024);
                        dst.truncate(new_len - n.min(new_len));
                        dst.extend_from_slice(&buf[..n]);
                    }
                }
            }
        });
    }
    tail
}

fn stderr_text(tail: &Arc<std::sync::Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&tail.lock().unwrap()).into_owned()
}

