use super::*;

pub(super) fn validate_output(path: &Path) -> Result<()> {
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
        Some(ext) if ext.eq_ignore_ascii_case("mkv") || ext.eq_ignore_ascii_case("webm") => header[..4] == [0x1A, 0x45, 0xDF, 0xA3],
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
pub(super) fn remux_video_only(mkv_path: &Path, mp4_path: &Path) -> (PathBuf, OutputFormat, bool) {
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
pub(super) fn mux_audio(video_in: &Path, pcm: &Path, out: &Path, faststart: bool) -> Result<()> {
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
pub(super) fn usable_audio_sidecar(path: Option<&Path>) -> Option<PathBuf> {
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
pub(super) fn remove_intermediate(mkv_path: &Path) {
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
pub(super) fn drain_stderr(
    stderr: Option<std::process::ChildStderr>,
) -> Arc<std::sync::Mutex<Vec<u8>>> {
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

pub(super) fn stderr_text(tail: &Arc<std::sync::Mutex<Vec<u8>>>) -> String {
    String::from_utf8_lossy(&tail.lock().unwrap()).into_owned()
}
