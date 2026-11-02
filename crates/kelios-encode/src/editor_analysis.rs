//! Local source-clock evidence only. No network, editor mutation or diagnosis.
//! Callers must resolve owned assets and authorize ranges before invocation.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub const ANALYSIS_VERSION: u32 = 1;
pub const MAX_ANALYSIS_SECONDS: f64 = 120.0;
pub const MAX_ANALYSIS_FRAMES: usize = 8;
const SAMPLE_RATE: usize = 16_000;
const AUDIO_BYTES: usize = 120 * SAMPLE_RATE * 2;
const FRAME_BYTES: usize = 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
pub struct AudioLevelWindow {
    pub source_start_seconds: f64,
    pub source_end_seconds: f64,
    pub rms_dbfs: f64,
    pub peak_dbfs: f64,
    /// An amplitude measurement, NOT verified silence, speech or a mistake.
    pub low_amplitude: bool,
}

#[derive(Debug, Clone)]
pub struct LocalAudioEvidence {
    pub version: u32,
    pub source_start_seconds: f64,
    pub requested_duration_seconds: f64,
    pub decoded_duration_seconds: f64,
    pub windows: Vec<AudioLevelWindow>,
}

#[derive(Debug)]
pub struct LocalFrameEvidence {
    pub version: u32,
    /// Requested source timestamp; not a claim of exact decoded-frame PTS.
    pub requested_source_seconds: f64,
    pub decoded_source_seconds: f64,
    pub jpeg: Vec<u8>,
}

pub struct LocalImageEvidence {
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
}

/// Decode a single local image without loading URLs or following SVG image
/// references. Only the normalized, bounded preview leaves the native process.
pub fn extract_local_image(source: &Path, cancel: &AtomicBool) -> Result<LocalImageEvidence> {
    if cancel.load(Ordering::Acquire) {
        bail!("image inspection canceled");
    }
    if source
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
    {
        let mut input = std::fs::File::open(source)?;
        let mut bytes = Vec::new();
        Read::by_ref(&mut input)
            .take(4 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 4 * 1024 * 1024 {
            bail!("vector preview exceeds limits");
        }
        let mut options = resvg::usvg::Options::default();
        options.fontdb = system_element_fonts().clone();
        let rejected = Arc::new(AtomicBool::new(false));
        let external = rejected.clone();
        let embedded = rejected.clone();
        options.image_href_resolver.resolve_string = Box::new(move |_, _| {
            external.store(true, Ordering::Release);
            None
        });
        options.image_href_resolver.resolve_data = Box::new(move |_, _, _| {
            embedded.store(true, Ordering::Release);
            None
        });
        let tree = resvg::usvg::Tree::from_data(&bytes, &options)?;
        if rejected.load(Ordering::Acquire) {
            bail!("vector image references are not authorized; use a raster image");
        }
        let size = tree.size();
        let scale = (1024.0 / size.width().max(size.height())).min(1.0);
        let mut pixels = resvg::tiny_skia::Pixmap::new(
            (size.width() * scale).round().max(1.0) as u32,
            (size.height() * scale).round().max(1.0) as u32,
        )
        .context("invalid vector canvas")?;
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(scale, scale),
            &mut pixels.as_mut(),
        );
        if cancel.load(Ordering::Acquire) {
            bail!("image inspection canceled");
        }
        let bytes = pixels.encode_png()?;
        if bytes.len() > FRAME_BYTES {
            bail!("vector preview exceeds limits");
        }
        return Ok(LocalImageEvidence {
            mime_type: "image/png",
            bytes,
        });
    }
    let mut command = ffmpeg_command();
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-max_alloc",
            "268435456",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(source)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-frames:v",
            "1",
            "-vf",
            "scale=1024:1024:force_original_aspect_ratio=decrease",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
    let bytes = decode_bounded(command, FRAME_BYTES, cancel, Duration::from_secs(10))?.0;
    if !bytes.starts_with(&[0xff, 0xd8]) || !bytes.ends_with(&[0xff, 0xd9]) {
        bail!("invalid image preview");
    }
    Ok(LocalImageEvidence {
        mime_type: "image/jpeg",
        bytes,
    })
}

fn validate_range(start: f64, duration: f64) -> Result<()> {
    if !start.is_finite()
        || !duration.is_finite()
        || start < 0.0
        || start > 604_800.0
        || duration <= 0.0
        || duration > MAX_ANALYSIS_SECONDS
    {
        bail!("invalid or excessive local analysis range");
    }
    Ok(())
}

fn bounded_drain(
    mut input: impl Read,
    limit: usize,
    exceeded: &AtomicBool,
) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let count = input.read(&mut chunk)?;
        if count == 0 {
            return Ok(bytes);
        }
        let remaining = limit.saturating_sub(bytes.len());
        bytes.extend_from_slice(&chunk[..count.min(remaining)]);
        if count > remaining {
            exceeded.store(true, Ordering::Release);
        }
        // Continue draining until the owner kills/reaps the process. Stopping
        // reads at the byte limit could deadlock FFmpeg on a full pipe.
    }
}

fn decode_bounded(
    mut command: Command,
    limit: usize,
    cancel: &AtomicBool,
    deadline: Duration,
) -> Result<(Vec<u8>, Vec<u8>)> {
    if cancel.load(Ordering::Acquire) {
        bail!("local analysis canceled");
    }
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start local analysis")?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let exceeded = Arc::new(AtomicBool::new(false));
    let output_limit = exceeded.clone();
    let error_limit = exceeded.clone();
    let output = thread::spawn(move || bounded_drain(stdout, limit, &output_limit));
    let errors = thread::spawn(move || bounded_drain(stderr, 64 * 1024, &error_limit));
    let started = Instant::now();
    let outcome = loop {
        if cancel.load(Ordering::Acquire) {
            break Err(anyhow::anyhow!("local analysis canceled"));
        }
        if exceeded.load(Ordering::Acquire) {
            break Err(anyhow::anyhow!("local analysis byte limit exceeded"));
        }
        if started.elapsed() >= deadline {
            break Err(anyhow::anyhow!("local analysis timed out"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => thread::sleep(Duration::from_millis(10)),
            Err(error) => break Err(error.into()),
        }
    };
    if outcome.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let bytes = output
        .join()
        .map_err(|_| anyhow::anyhow!("local analysis reader failed"))??;
    // Never expose FFmpeg stderr: it may contain paths or media metadata.
    let diagnostic = errors
        .join()
        .map_err(|_| anyhow::anyhow!("local analysis diagnostics failed"))??;
    let status = outcome?;
    if exceeded.load(Ordering::Acquire) {
        bail!("local analysis byte limit exceeded");
    }
    if cancel.load(Ordering::Acquire) {
        bail!("local analysis canceled");
    }
    if !status.success() || bytes.is_empty() {
        bail!("local media could not be decoded");
    }
    Ok((bytes, diagnostic))
}

fn level_windows(pcm: &[u8], start: f64) -> Result<Vec<AudioLevelWindow>> {
    if pcm.is_empty() || pcm.len() % 2 != 0 || pcm.len() > AUDIO_BYTES {
        bail!("invalid analysis PCM");
    }
    let dbfs = |amplitude: f64| 20.0 * amplitude.max(1e-6).log10();
    Ok(pcm
        .chunks(SAMPLE_RATE / 10 * 2)
        .enumerate()
        .map(|(index, window)| {
            let mut squares = 0.0;
            let mut peak = 0.0f64;
            for pair in window.chunks_exact(2) {
                let sample = f64::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.0;
                squares += sample * sample;
                peak = peak.max(sample.abs());
            }
            let rms = (squares / (window.len() / 2) as f64).sqrt();
            AudioLevelWindow {
                source_start_seconds: start + index as f64 * 0.1,
                source_end_seconds: start
                    + index as f64 * 0.1
                    + (window.len() / 2) as f64 / SAMPLE_RATE as f64,
                rms_dbfs: dbfs(rms),
                peak_dbfs: dbfs(peak),
                low_amplitude: rms < 0.0031622776601683794 && peak < 0.01,
            }
        })
        .collect())
}

pub fn analyze_local_audio(
    source: &Path,
    start: f64,
    duration: f64,
    cancel: &AtomicBool,
) -> Result<LocalAudioEvidence> {
    validate_range(start, duration)?;
    let mut command = ffmpeg_command();
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "file,pipe",
            "-ss",
            &format!("{start:.6}"),
            "-i",
        ])
        .arg(source)
        .args([
            "-t",
            &format!("{duration:.6}"),
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ]);
    let pcm = decode_bounded(command, AUDIO_BYTES, cancel, DEADLINE)?.0;
    Ok(LocalAudioEvidence {
        version: ANALYSIS_VERSION,
        source_start_seconds: start,
        requested_duration_seconds: duration,
        decoded_duration_seconds: (pcm.len() / 2) as f64 / SAMPLE_RATE as f64,
        windows: level_windows(&pcm, start)?,
    })
}

/// Bounded mono WAV for explicitly approved transcription; never a whole file.
pub fn extract_analysis_audio_wav(
    source: &Path,
    start: f64,
    duration: f64,
    cancel: &AtomicBool,
) -> Result<Vec<u8>> {
    validate_range(start, duration)?;
    let mut command = ffmpeg_command();
    command
        .args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "2",
            "-protocol_whitelist",
            "file,pipe",
            "-ss",
            &format!("{start:.6}"),
            "-i",
        ])
        .arg(source)
        .args([
            "-t",
            &format!("{duration:.6}"),
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
            "-f",
            "s16le",
            "pipe:1",
        ]);
    let pcm = decode_bounded(command, AUDIO_BYTES, cancel, DEADLINE)?.0;
    if pcm.len() % 2 != 0 {
        bail!("invalid transcription samples");
    }
    let size = pcm.len() as u32;
    let mut wav = Vec::with_capacity(pcm.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(size + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&32000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend_from_slice(&pcm);
    Ok(wav)
}

pub fn extract_local_frames(
    source: &Path,
    start: f64,
    duration: f64,
    timestamps: &[f64],
    cancel: &AtomicBool,
) -> Result<Vec<LocalFrameEvidence>> {
    validate_range(start, duration)?;
    if timestamps.is_empty()
        || timestamps.len() > MAX_ANALYSIS_FRAMES
        || timestamps
            .iter()
            .any(|t| !t.is_finite() || *t < start || *t >= start + duration)
        || timestamps.windows(2).any(|pair| pair[0] >= pair[1])
    {
        bail!("invalid frame timestamps or frame count");
    }
    let started = Instant::now();
    let mut frames = Vec::new();
    for timestamp in timestamps {
        if started.elapsed() >= DEADLINE {
            bail!("local frame batch timed out");
        }
        let mut command = ffmpeg_command();
        command
            .args([
                "-v",
                "info",
                "-copyts",
                "-nostdin",
                "-threads",
                "2",
                "-filter_threads",
                "1",
                "-protocol_whitelist",
                "file,pipe",
                "-ss",
                &format!("{timestamp:.6}"),
                "-i",
            ])
            .arg(source)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-frames:v",
                "1",
                "-vf",
                "showinfo,scale=960:540:force_original_aspect_ratio=decrease",
                "-c:v",
                "mjpeg",
                "-q:v",
                "3",
                "-f",
                "image2pipe",
                "pipe:1",
            ]);
        // Preserve source PTS for consent range checks, rather than assuming
        // an input seek necessarily returns the requested frame timestamp.
        let (jpeg, diagnostic) = decode_bounded(
            command,
            FRAME_BYTES,
            cancel,
            DEADLINE.saturating_sub(started.elapsed()),
        )?;
        let decoded_source_seconds =
            first_frame_pts(&diagnostic).context("analysis frame timestamp unavailable")?;
        if decoded_source_seconds < start || decoded_source_seconds >= start + duration {
            bail!("decoded frame exceeds the approved source range");
        }
        if !jpeg.starts_with(&[0xff, 0xd8]) || !jpeg.ends_with(&[0xff, 0xd9]) {
            bail!("invalid analysis frame");
        }
        frames.push(LocalFrameEvidence {
            version: ANALYSIS_VERSION,
            requested_source_seconds: *timestamp,
            decoded_source_seconds,
            jpeg,
        });
    }
    Ok(frames)
}

fn first_frame_pts(diagnostic: &[u8]) -> Option<f64> {
    String::from_utf8_lossy(diagnostic)
        .lines()
        .filter(|line| line.contains("Parsed_showinfo") && line.contains("pts_time:"))
        .find_map(|line| {
            line.split_once("pts_time:")?
                .1
                .split_whitespace()
                .next()?
                .parse::<f64>()
                .ok()
                .filter(|time| time.is_finite() && *time >= 0.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_decoder_produces_range_checked_frames_audio_and_bounded_timeout() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("fixture.mp4");
        let result = ffmpeg_command()
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let cancel = AtomicBool::new(false);
        let frames = extract_local_frames(&source, 0.5, 1.0, &[0.5, 1.0], &cancel).unwrap();
        assert_eq!(frames.len(), 2);
        for frame in frames {
            assert!(frame.decoded_source_seconds >= 0.5 && frame.decoded_source_seconds < 1.5);
            assert!(frame.jpeg.len() <= FRAME_BYTES);
        }
        let audio = analyze_local_audio(&source, 0.5, 1.0, &cancel).unwrap();
        assert!((audio.decoded_duration_seconds - 1.0).abs() < 0.02);
        assert!(audio.windows.iter().all(|window| !window.low_amplitude));
        let wav = extract_analysis_audio_wav(&source, 0.5, 1.0, &cancel).unwrap();
        assert!(wav.starts_with(b"RIFF"));
        assert!(wav.len() <= AUDIO_BYTES + 44);
        let mut slow = ffmpeg_command();
        slow.args(["-v", "error", "-nostdin", "-re", "-i"])
            .arg(&source)
            .args(["-f", "s16le", "-ac", "1", "-ar", "16000", "pipe:1"]);
        assert!(decode_bounded(slow, AUDIO_BYTES, &cancel, Duration::from_millis(20)).is_err());
    }
    #[test]
    fn still_images_are_bounded_and_svg_references_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("image.svg");
        let cancel = AtomicBool::new(false);
        std::fs::write(&path,r##"<svg xmlns="http://www.w3.org/2000/svg" width="4000" height="2000"><rect width="4000" height="2000" fill="#f00"/></svg>"##).unwrap();
        let image = extract_local_image(&path, &cancel).unwrap();
        assert_eq!(image.mime_type, "image/png");
        let raster = resvg::tiny_skia::Pixmap::decode_png(&image.bytes).unwrap();
        assert_eq!((raster.width(), raster.height()), (1024, 512));
        assert!(
            raster
                .pixels()
                .iter()
                .all(|p| p.red() == 255 && p.green() == 0)
        );
        let png = root.path().join("image.png");
        std::fs::write(&png, &image.bytes).unwrap();
        let raster = extract_local_image(&png, &cancel).unwrap();
        assert_eq!(raster.mime_type, "image/jpeg");
        assert!(raster.bytes.len() <= FRAME_BYTES);
        for href in [
            "file:///private/picture.png",
            "https://example.invalid/picture.png",
            "data:image/png;base64,aGVsbG8=",
        ] {
            std::fs::write(&path,format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><image href="{href}" width="100" height="100"/></svg>"#)).unwrap();
            assert!(extract_local_image(&path, &cancel).is_err(), "{href}");
        }
        assert!(extract_local_image(&png, &AtomicBool::new(true)).is_err());
    }
    #[test]
    fn range_limits_fail_closed() {
        for (start, duration) in [(f64::NAN, 1.0), (-1.0, 1.0), (0.0, 121.0), (0.0, 0.0)] {
            assert!(validate_range(start, duration).is_err());
        }
        assert!(validate_range(1.0, 120.0).is_ok());
    }
    #[test]
    fn low_amplitude_is_not_speech_or_mistake_detection() {
        let quiet = vec![0u8; 3200];
        let levels = level_windows(&quiet, 4.0).unwrap();
        assert_eq!(levels.len(), 1);
        assert!(levels[0].low_amplitude);
        assert!(levels[0].rms_dbfs.is_finite());
        assert!((levels[0].source_end_seconds - 4.1).abs() < 1e-9);
        let loud: Vec<_> = (0..1600).flat_map(|_| 16000i16.to_le_bytes()).collect();
        assert!(!level_windows(&loud, 0.0).unwrap()[0].low_amplitude);
    }
    #[test]
    fn byte_limit_keeps_memory_bounded() {
        let exceeded = AtomicBool::new(false);
        assert_eq!(
            bounded_drain(&[1u8; 64][..], 8, &exceeded).unwrap().len(),
            8
        );
        assert!(exceeded.load(Ordering::Acquire));
    }
    #[test]
    fn invalid_frames_and_cancellation_do_not_start_decode() {
        let canceled = AtomicBool::new(true);
        assert!(extract_local_frames(Path::new("missing"), 0.0, 1.0, &[1.0], &canceled).is_err());
        assert!(
            extract_local_frames(Path::new("missing"), 0.0, 1.0, &[0.5; 9], &canceled).is_err()
        );
        assert!(analyze_local_audio(Path::new("missing"), 0.0, 1.0, &canceled).is_err());
    }
}
