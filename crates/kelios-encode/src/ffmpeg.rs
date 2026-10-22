use super::*;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// `ffmpeg` preconfigured to run silently in the background.
pub(super) fn ffmpeg_command() -> Command {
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
pub(super) fn ffmpeg_path() -> PathBuf {
    if let Some(path) = std::env::var_os("KELIOS_FFMPEG").filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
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
    PathBuf::from("ffmpeg")
}

/// Lightweight metadata needed when an existing combined recording is opened
/// in the editor. This intentionally uses the packaged FFmpeg rather than
/// introducing a second native media dependency.
#[derive(Debug, Clone, Copy)]
pub struct MediaProbe {
    /// Conservative MP4 stream-copy eligibility; unknown codecs are rendered.
    pub video_h264: bool,
    pub video_alpha_vp9: bool,
    pub duration_s: f64,
    pub fps: u32,
    pub has_audio: bool,
    /// Identifies a mono stream so the editor can explicitly duplicate it into
    /// stereo, matching Web Audio's speaker upmix without a -3dB rematrix.
    pub audio_mono: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

pub fn probe_media(path: &Path) -> Result<MediaProbe> {
    let output = ffmpeg_command()
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(path)
        .output()
        .with_context(|| format!("failed to inspect {}", path.display()))?;
    let description = String::from_utf8_lossy(&output.stderr);
    let fps = parse_ffmpeg_fps(&description).unwrap_or(30).max(1);
    let dimensions = parse_ffmpeg_dimensions(&description);
    // Still-image inputs have dimensions but no container duration. Timeline
    // placement supplies their duration; callers importing video/audio still
    // reject a zero duration rather than inventing one.
    let duration_s = parse_ffmpeg_duration(&description)
        .or_else(|| dimensions.map(|_| 0.0))
        .with_context(|| format!("could not determine duration for {}", path.display()))?;
    Ok(MediaProbe {
        video_alpha_vp9:description.lines().any(|l|l.contains("Video: vp9")) && description.lines().any(|l|l.trim().to_ascii_lowercase().split_once(':').is_some_and(|(key,value)|key.trim()=="alpha_mode" && value.trim()=="1")),
        video_h264: description
            .lines()
            .filter_map(|line| {
                line.split_once("Video:")
                    .map(|(_, codec)| codec.trim_start())
            })
            .next()
            .is_some_and(|codec| codec.starts_with("h264 ") || codec.starts_with("h264,")),
        duration_s,
        fps,
        has_audio: description.lines().any(|line| line.contains("Audio:")),
        audio_mono: description
            .lines()
            .filter(|line| line.contains("Audio:"))
            .any(|line| {
                line.split(',')
                    .any(|field| matches!(field.trim(), "mono" | "1 channels"))
            }),
        width: dimensions.map(|value| value.0),
        height: dimensions.map(|value| value.1),
    })
}

pub(super) fn parse_ffmpeg_dimensions(description: &str) -> Option<(u32, u32)> {
    description
        .lines()
        .find(|line| line.contains("Video:"))?
        .split(|character: char| character == ',' || character.is_whitespace())
        .find_map(|field| {
            let (width, height) = field.trim().split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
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
        for sample in carry[..complete].as_chunks::<4>().0 {
            let value = f32::from_le_bytes(*sample).clamp(-1.0, 1.0);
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

pub(super) fn parse_ffmpeg_duration(description: &str) -> Option<f64> {
    let value = description.split("Duration:").nth(1)?.trim_start();
    let timestamp = value.split(',').next()?;
    let mut fields = timestamp.split(':');
    let hours: f64 = fields.next()?.trim().parse().ok()?;
    let minutes: f64 = fields.next()?.trim().parse().ok()?;
    let seconds: f64 = fields.next()?.trim().parse().ok()?;
    let total = hours * 3600.0 + minutes * 60.0 + seconds;
    total.is_finite().then_some(total)
}

pub(super) fn parse_ffmpeg_fps(description: &str) -> Option<u32> {
    description.lines().find_map(|line| {
        if !line.contains("Video:") {
            return None;
        }
        let before_fps = line.split(" fps").next()?;
        let value = before_fps.rsplit_once(',')?.1.trim();
        value.parse::<f64>().ok().map(|fps| fps.round() as u32)
    })
}
