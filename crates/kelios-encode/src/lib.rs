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

/// Windows creation flag that keeps the ffmpeg console window from flashing
/// over the UI (the encoder is spawned from a windowed app).
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `ffmpeg` preconfigured to run silently in the background.
fn ffmpeg_command() -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(ffmpeg_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Resolves a packaged FFmpeg first, with an explicit deployment override and
/// PATH as the development fallback. A release can place `ffmpeg.exe` beside
/// the application or under `resources/bin` without changing code.
fn ffmpeg_path() -> PathBuf {
    if let Some(path) = std::env::var_os("KELIOS_FFMPEG").filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            #[cfg(windows)]
            let candidates = [
                dir.join("ffmpeg.exe"),
                dir.join("ffmpeg-x86_64-pc-windows-msvc.exe"),
                dir.join("ffmpeg-aarch64-pc-windows-msvc.exe"),
                dir.join("resources").join("ffmpeg.exe"),
                dir.join("resources").join("bin").join("ffmpeg.exe"),
            ];
            #[cfg(not(windows))]
            let candidates = [
                dir.join("ffmpeg"),
                dir.join("resources").join("ffmpeg"),
                dir.join("resources").join("bin").join("ffmpeg"),
            ];
            if let Some(path) = candidates.into_iter().find(|path| path.is_file()) {
                return path;
            }
        }
    }
    PathBuf::from("ffmpeg")
}

/// Lightweight metadata needed when an existing combined recording is opened
/// in the editor. This intentionally uses the packaged FFmpeg rather than
/// introducing a second native media dependency.
#[derive(Debug, Clone, Copy)]
pub struct MediaProbe {
    pub duration_s: f64,
    pub fps: u32,
    pub has_audio: bool,
}

pub fn probe_media(path: &Path) -> Result<MediaProbe> {
    let output = ffmpeg_command()
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(path)
        .output()
        .with_context(|| format!("failed to inspect {}", path.display()))?;
    let description = String::from_utf8_lossy(&output.stderr);
    let duration_s = parse_ffmpeg_duration(&description)
        .with_context(|| format!("could not determine duration for {}", path.display()))?;
    let fps = parse_ffmpeg_fps(&description).unwrap_or(30).clamp(1, 240);
    Ok(MediaProbe {
        duration_s,
        fps,
        has_audio: description.lines().any(|line| line.contains("Audio:")),
    })
}

/// Creates a browser-friendly still image for editor project cards.
///
/// The WebView cannot reliably seek every container/codec Kelios records
/// (notably MKV), so thumbnails are decoded by the same packaged FFmpeg used
/// by the recording pipeline. The temporary file prevents a failed decode
/// from leaving a corrupt cache entry behind.
pub fn generate_media_thumbnail(source: &Path, destination: &Path) -> Result<()> {
    let parent = destination
        .parent()
        .context("thumbnail destination has no parent directory")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("failed to create thumbnail cache at {}", parent.display()))?;

    let temporary = destination.with_extension(format!("{}.tmp.jpg", std::process::id()));
    let _ = std::fs::remove_file(&temporary);

    let render = |seek: Option<&str>| -> Result<()> {
        let mut command = ffmpeg_command();
        command.args(["-hide_banner", "-v", "error", "-nostdin", "-y"]);
        if let Some(timestamp) = seek {
            command.args(["-ss", timestamp]);
        }
        let output = command
            .arg("-i")
            .arg(source)
            .args([
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-vf",
                "scale=640:-2:force_original_aspect_ratio=decrease",
                "-q:v",
                "3",
                "-update",
                "1",
            ])
            .arg(&temporary)
            .output()
            .with_context(|| format!("failed to decode thumbnail for {}", source.display()))?;
        if !output.status.success() {
            bail!(
                "FFmpeg could not decode thumbnail for {}: {}",
                source.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        let valid = temporary
            .metadata()
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false);
        if !valid {
            bail!(
                "FFmpeg produced an empty thumbnail for {}",
                source.display()
            );
        }
        Ok(())
    };

    // A short seek avoids the initial black frame common to capture sessions.
    // Very short clips fall back to their first decodable frame.
    if render(Some("0.5")).is_err() {
        let _ = std::fs::remove_file(&temporary);
        if let Err(error) = render(None) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
    }

    if destination.exists() {
        std::fs::remove_file(destination).with_context(|| {
            format!(
                "failed to replace stale thumbnail {}",
                destination.display()
            )
        })?;
    }
    std::fs::rename(&temporary, destination)
        .with_context(|| format!("failed to publish thumbnail {}", destination.display()))?;
    Ok(())
}

/// Decodes only the first embedded audio stream to a small mono stream and
/// produces a bounded peak envelope. The full recording is never held in
/// memory and no temporary decoded file is created.
pub fn summarize_media_audio(path: &Path) -> Result<Option<AudioWaveform>> {
    const SAMPLE_RATE: usize = 8_000;
    const MAX_POINTS: usize = 200_000;
    let duration_s = probe_media(path)
        .map(|probe| probe.duration_s)
        .unwrap_or(0.0);
    let points_per_second = if duration_s > 0.0 {
        (MAX_POINTS as f64 / duration_s)
            .floor()
            .clamp(1.0, DEFAULT_WAVEFORM_POINTS_PER_SECOND as f64) as u32
    } else {
        DEFAULT_WAVEFORM_POINTS_PER_SECOND
    };
    let samples_per_point = SAMPLE_RATE / points_per_second as usize;
    let mut child = ffmpeg_command()
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args([
            "-map", "0:a:0", "-vn", "-ac", "1", "-ar", "8000", "-f", "f32le", "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("failed to decode audio from {}", path.display()))?;
    let stderr = drain_stderr(child.stderr.take());
    let mut stdout = child
        .stdout
        .take()
        .context("FFmpeg audio pipe is unavailable")?;
    let mut bytes = [0u8; 16 * 1024];
    let mut carry = Vec::with_capacity(3);
    let mut peaks = Vec::new();
    let mut point_min = 1.0f32;
    let mut point_max = -1.0f32;
    let mut point_samples = 0usize;

    loop {
        let read = stdout
            .read(&mut bytes)
            .context("failed to read decoded audio")?;
        if read == 0 {
            break;
        }
        carry.extend_from_slice(&bytes[..read]);
        let complete = carry.len() / 4 * 4;
        for sample in carry[..complete].chunks_exact(4) {
            let value = f32::from_le_bytes(sample.try_into().unwrap()).clamp(-1.0, 1.0);
            point_min = point_min.min(value);
            point_max = point_max.max(value);
            point_samples += 1;
            if point_samples == samples_per_point {
                if peaks.len() < MAX_POINTS {
                    peaks.push(WaveformPeak(
                        (point_min * i16::MAX as f32).round() as i16,
                        (point_max * i16::MAX as f32).round() as i16,
                    ));
                }
                point_min = 1.0;
                point_max = -1.0;
                point_samples = 0;
            }
        }
        carry.drain(..complete);
    }
    if point_samples > 0 && peaks.len() < MAX_POINTS {
        peaks.push(WaveformPeak(
            (point_min * i16::MAX as f32).round() as i16,
            (point_max * i16::MAX as f32).round() as i16,
        ));
    }
    let status = child.wait().context("failed to finish audio analysis")?;
    if !status.success() {
        let error = stderr_text(&stderr);
        if error.contains("matches no streams") || error.contains("does not contain any stream") {
            return Ok(None);
        }
        anyhow::bail!("FFmpeg audio analysis failed: {error}");
    }
    Ok((!peaks.is_empty()).then_some(AudioWaveform {
        points_per_second,
        peaks,
    }))
}

fn parse_ffmpeg_duration(description: &str) -> Option<f64> {
    let value = description.split("Duration:").nth(1)?.trim_start();
    let timestamp = value.split(',').next()?;
    let mut fields = timestamp.split(':');
    let hours: f64 = fields.next()?.trim().parse().ok()?;
    let minutes: f64 = fields.next()?.trim().parse().ok()?;
    let seconds: f64 = fields.next()?.trim().parse().ok()?;
    let total = hours * 3600.0 + minutes * 60.0 + seconds;
    total.is_finite().then_some(total)
}

fn parse_ffmpeg_fps(description: &str) -> Option<u32> {
    description.lines().find_map(|line| {
        if !line.contains("Video:") {
            return None;
        }
        let before_fps = line.split(" fps").next()?;
        let value = before_fps.rsplit_once(',')?.1.trim();
        value.parse::<f64>().ok().map(|fps| fps.round() as u32)
    })
}

/// Hardware/software encoder chosen for a recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    VideoToolbox,
    Nvenc,
    QuickSync,
    Amf,
    X264,
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Backend::VideoToolbox => f.write_str("h264_videotoolbox"),
            Backend::Nvenc => f.write_str("h264_nvenc"),
            Backend::QuickSync => f.write_str("h264_qsv"),
            Backend::Amf => f.write_str("h264_amf"),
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
    failure: Arc<std::sync::Mutex<Option<String>>>,
    join: Option<JoinHandle<()>>,
}

impl EncoderHandle {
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

/// Spawns the encoder thread. The recording is finalized when the frame
/// channel closes (all senders dropped) or the thread receives an invalid
/// frame; results are delivered through the returned handle.
pub fn spawn_encoder(config: EncodeConfig, rx: Receiver<EncodedFrame>) -> EncoderHandle {
    let (result_tx, result_rx) = crossbeam_channel::bounded(1);
    let failure = Arc::new(std::sync::Mutex::new(None));
    let thread_failure = failure.clone();
    let join = thread::Builder::new()
        .name("kelios-encode".into())
        .spawn(move || {
            let result = run_encoder(&config, rx);
            if let Err(err) = &result {
                *thread_failure.lock().unwrap() = Some(format!("{err:#}"));
            }
            let _ = result_tx.send(result);
        })
        .expect("failed to spawn encoder thread");
    EncoderHandle {
        result_rx,
        failure,
        join: Some(join),
    }
}

fn run_encoder(config: &EncodeConfig, rx: Receiver<EncodedFrame>) -> Result<RecordingOutput> {
    if config.width == 0 || config.height == 0 || config.fps == 0 {
        bail!("encoder dimensions and frame rate must be non-zero");
    }
    std::fs::create_dir_all(&config.out_dir)
        .with_context(|| format!("create_dir_all {}", config.out_dir.display()))?;
    let mkv_path = config
        .out_dir
        .join(format!("{}.mkv", config.recording_name));
    let mp4_path = config
        .out_dir
        .join(format!("{}.mp4", config.recording_name));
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
        Backend::VideoToolbox => {
            args.extend([
                "-c:v".into(),
                "h264_videotoolbox".into(),
                "-realtime".into(),
                "true".into(),
                "-allow_sw".into(),
                "1".into(),
                "-b:v".into(),
                "12M".into(),
            ]);
        }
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
        Backend::QuickSync | Backend::Amf => {
            args.extend([
                "-c:v".into(),
                backend.to_string(),
                "-b:v".into(),
                "12M".into(),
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
    if config.width % 2 != 0 || config.height % 2 != 0 {
        let pad = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
        if let Some(index) = args.iter().position(|arg| arg == "-vf") {
            args[index + 1].push(',');
            args[index + 1].push_str(pad);
        } else {
            args.extend(["-vf".into(), pad.into()]);
        }
    }
    args.extend(["-pix_fmt".into(), "yuv420p".into()]);
    args.extend([
        "-colorspace".into(),
        "bt709".into(),
        "-color_primaries".into(),
        "bt709".into(),
        "-color_trc".into(),
        "bt709".into(),
        "-color_range".into(),
        "tv".into(),
    ]);
    // Write the same colour description into H.264 VUI, not only the
    // container metadata. Players can then render consistently after remux.
    args.extend([
        "-bsf:v".into(),
        "h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0".into(),
    ]);
    args.extend(["-g".into(), config.fps.saturating_mul(2).to_string()]);
    args.push(mkv_path.to_string_lossy().into_owned());

    info!(
        "spawning ffmpeg ({}): {}x{} @{}fps",
        backend, config.width, config.height, config.fps
    );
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

    let expected = (config.width as usize)
        .checked_mul(config.height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .context("encoder frame dimensions overflow addressable memory")?;
    let mut frames_written: u64 = 0;
    let started = Instant::now();

    for frame in rx {
        if frame.data.len() != expected {
            let _ = child.kill();
            drop(stdin);
            let _ = child.wait();
            bail!("frame size mismatch fed to encoder");
        }
        if frames_written % (config.fps.max(1) as u64 * 5) == 0 {
            let free = fs2::available_space(&config.out_dir).unwrap_or(u64::MAX);
            if free < 128 * 1024 * 1024 {
                let _ = child.kill();
                drop(stdin);
                let _ = child.wait();
                bail!("recording stopped because available disk space fell below 128 MB");
            }
        }
        if let Err(err) = stdin.write_all(&frame.data) {
            let _ = child.kill();
            drop(stdin);
            let _ = child.wait();
            let stderr = stderr_text(&stderr_tail);
            bail!("ffmpeg stdin write failed: {err} — {stderr}");
        }
        frames_written += 1;
    }

    // Channel closed → finalize the MKV.
    if let Err(err) = stdin.flush() {
        let _ = child.kill();
        drop(stdin);
        let _ = child.wait();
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
    let audio_pcm = usable_audio_sidecar(config.audio_pcm.as_deref());
    let (output_path, saved_as, has_audio) = match config.format {
        // MP4 was requested: remux MKV → MP4 (instant for video-only via
        // stream copy; re-muxed with AAC when an audio sidecar exists) and
        // drop the intermediates. If the remux cannot run, deliver the
        // finished MKV instead of erroring out with no usable video at all.
        OutputFormat::Mp4 => {
            if let Some(pcm) = audio_pcm {
                match mux_audio(&mkv_path, &pcm, &mp4_path, true) {
                    Ok(()) => {
                        remove_intermediate(&mkv_path);
                        remove_intermediate(&pcm);
                        info!("MP4 remuxed with audio: {}", mp4_path.display());
                        (mp4_path, OutputFormat::Mp4, true)
                    }
                    Err(err) => {
                        warn!("audio mux failed ({err:#}), retrying video-only remux");
                        let _ = std::fs::remove_file(&mp4_path);
                        let fallback = remux_video_only(&mkv_path, &mp4_path);
                        remove_intermediate(&pcm);
                        fallback
                    }
                }
            } else {
                remux_video_only(&mkv_path, &mp4_path)
            }
        }
        OutputFormat::Mkv => {
            if let Some(pcm) = audio_pcm {
                let tmp = config
                    .out_dir
                    .join(format!("{}.mux.mkv", config.recording_name));
                match mux_audio(&mkv_path, &pcm, &tmp, false) {
                    Ok(()) => {
                        remove_intermediate(&mkv_path);
                        if std::fs::rename(&tmp, &mkv_path).is_ok() {
                            remove_intermediate(&pcm);
                            info!("MKV muxed with audio: {}", mkv_path.display());
                            (mkv_path, OutputFormat::Mkv, true)
                        } else {
                            remove_intermediate(&pcm);
                            warn!("could not replace MKV with muxed version, keeping both");
                            (tmp, OutputFormat::Mkv, true)
                        }
                    }
                    Err(err) => {
                        let _ = std::fs::remove_file(&tmp);
                        remove_intermediate(&pcm);
                        warn!("audio mux failed ({err:#}), keeping video-only MKV");
                        (mkv_path, OutputFormat::Mkv, false)
                    }
                }
            } else {
                (mkv_path, OutputFormat::Mkv, false)
            }
        }
    };

    validate_output(&output_path)?;
    Ok(RecordingOutput {
        output_path,
        format: saved_as,
        frames_written,
        backend,
        fps: config.fps,
        duration_s: frames_written as f64 / config.fps as f64,
        has_audio,
    })
}

fn validate_output(path: &Path) -> Result<()> {
    let metadata = std::fs::metadata(path)
        .with_context(|| format!("final recording is missing: {}", path.display()))?;
    if metadata.len() < 1_024 {
        bail!("final recording is unexpectedly small: {}", path.display());
    }
    // FFmpeg's successful encode/mux exit already verifies its media graph.
    // Check the container signature here without launching a second decoder:
    // cold-scanning a just-created recording can otherwise stall Stop for
    // several seconds under antivirus/indexing load.
    let mut header = [0u8; 12];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut header))
        .with_context(|| format!("could not inspect final recording: {}", path.display()))?;
    let valid = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("mp4") => &header[4..8] == b"ftyp",
        Some(ext) if ext.eq_ignore_ascii_case("mkv") => header[..4] == [0x1A, 0x45, 0xDF, 0xA3],
        _ => false,
    };
    if !valid {
        bail!(
            "final recording has an invalid container header: {}",
            path.display()
        );
    }
    Ok(())
}

/// Video-only MKV → MP4 stream copy with MKV fallback (no re-encode).
fn remux_video_only(mkv_path: &Path, mp4_path: &Path) -> (PathBuf, OutputFormat, bool) {
    let remux = ffmpeg_command()
        .args(["-hide_banner", "-v", "warning", "-y", "-i"])
        .arg(mkv_path)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(mp4_path)
        .output();
    match remux {
        Ok(remux) if remux.status.success() => {
            remove_intermediate(mkv_path);
            info!("MP4 remuxed: {}", mp4_path.display());
            (mp4_path.to_path_buf(), OutputFormat::Mp4, false)
        }
        Ok(remux) => {
            let _ = std::fs::remove_file(mp4_path);
            warn!(
                "MP4 remux failed ({}), keeping the recording as MKV: {}",
                String::from_utf8_lossy(&remux.stderr).trim(),
                mkv_path.display()
            );
            (mkv_path.to_path_buf(), OutputFormat::Mkv, false)
        }
        Err(err) => {
            let _ = std::fs::remove_file(mp4_path);
            warn!(
                "failed to spawn ffmpeg for remux ({err}), keeping the recording as MKV: {}",
                mkv_path.display()
            );
            (mkv_path.to_path_buf(), OutputFormat::Mkv, false)
        }
    }
}

/// Muxes a raw f32le 48 kHz stereo sidecar with a finished video file:
/// stream-copied video plus fresh AAC audio. Used for both containers.
fn mux_audio(video_in: &Path, pcm: &Path, out: &Path, faststart: bool) -> Result<()> {
    let mut cmd = ffmpeg_command();
    cmd.arg("-hide_banner")
        .arg("-v")
        .arg("warning")
        .arg("-y")
        .arg("-i")
        .arg(video_in)
        .arg("-f")
        .arg("f32le")
        .arg("-ar")
        .arg("48000")
        .arg("-ac")
        .arg("2")
        .arg("-i")
        .arg(pcm)
        .arg("-c:v")
        .arg("copy")
        .arg("-c:a")
        .arg("aac")
        .arg("-b:a")
        .arg("160k")
        .arg("-af")
        .arg("apad")
        .arg("-shortest");
    if faststart {
        cmd.arg("-movflags").arg("+faststart");
    }
    let out = cmd
        .arg(out)
        .output()
        .context("failed to spawn ffmpeg for audio mux")?;
    if out.status.success() {
        Ok(())
    } else {
        bail!(
            "audio mux failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
}

/// Returns the sidecar path when it holds at least one 20 ms stereo f32
/// mixer packet, so short recordings retain audio. Deletes runt files;
/// video-only requests resolve to `None`.
fn usable_audio_sidecar(path: Option<&Path>) -> Option<PathBuf> {
    let path = path?;
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() >= 7_680 => Some(path.to_path_buf()),
        Ok(meta) => {
            warn!(
                "audio sidecar too short ({} bytes), delivering video-only",
                meta.len()
            );
            let _ = std::fs::remove_file(path);
            None
        }
        Err(_) => None,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ffmpeg_recording_metadata() {
        let description = "Duration: 01:02:03.50, start: 0.000000, bitrate: 1000 kb/s\n  Stream #0:0: Video: h264, yuv420p, 1920x1080, 59.94 fps, 60 tbr\n  Stream #0:1: Audio: aac, 48000 Hz";
        assert_eq!(parse_ffmpeg_duration(description), Some(3_723.5));
        assert_eq!(parse_ffmpeg_fps(description), Some(60));
    }
}
