//! Streaming decode to the canonical float32/stereo/48kHz WAV required by the
//! offline suppressors. No input changes, full-file allocation or shell calls.
use super::*;
use std::io::{Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
pub fn decode_creator_audio(source: &Path, destination: &Path, cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) || source == destination || destination.exists() {
        bail!("invalid or canceled audio decode");
    }
    let mut child = ffmpeg_command()
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(source)
        .args([
            "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("could not decode voice source")?;
    let mut input = child.stdout.take().unwrap();
    let path = destination.to_owned();
    let failed = Arc::new(AtomicBool::new(false));
    let writer_failed = failed.clone();
    let writer = thread::spawn(move || {
        let result = (|| -> Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            file.write_all(&[0; 44])?;
            let mut buffer = [0; 65536];
            let mut size = 0u64;
            loop {
                let count = input.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                size = size
                    .checked_add(count as u64)
                    .context("audio size overflow")?;
                if size > u64::from(u32::MAX - 36) {
                    bail!("audio exceeds standard WAV capacity");
                }
                file.write_all(&buffer[..count])?;
            }
            if size == 0 || size % 8 != 0 {
                bail!("incomplete decoded audio");
            }
            let mut header = Vec::with_capacity(44);
            header.extend_from_slice(b"RIFF");
            header.extend_from_slice(&(size as u32 + 36).to_le_bytes());
            header.extend_from_slice(b"WAVEfmt ");
            header.extend_from_slice(&16u32.to_le_bytes());
            header.extend_from_slice(&3u16.to_le_bytes());
            header.extend_from_slice(&2u16.to_le_bytes());
            header.extend_from_slice(&48000u32.to_le_bytes());
            header.extend_from_slice(&384000u32.to_le_bytes());
            header.extend_from_slice(&8u16.to_le_bytes());
            header.extend_from_slice(&32u16.to_le_bytes());
            header.extend_from_slice(b"data");
            header.extend_from_slice(&(size as u32).to_le_bytes());
            file.seek(SeekFrom::Start(0))?;
            file.write_all(&header)?;
            file.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            writer_failed.store(true, Ordering::Release);
        }
        result
    });
    let result = loop {
        if cancel.load(Ordering::Acquire) || failed.load(Ordering::Acquire) {
            break Err(anyhow::anyhow!("audio decode canceled or failed"));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(anyhow::anyhow!("audio decode failed"))
                };
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => break Err(e.into()),
        }
    };
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let written = writer
        .join()
        .map_err(|_| anyhow::anyhow!("audio writer failed"));
    let result = result.and_then(|_| written.and_then(|r| r));
    if result.is_err() {
        let _ = std::fs::remove_file(destination);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_streams_canonical_audio_and_preserves_source() {
        let root = std::env::temp_dir().join(format!(
            "kelios-voice-decode-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let source = root.join("raw.wav");
        let output = root.join("decoded.wav");
        assert!(
            ffmpeg_command()
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=16000",
                    "-t",
                    "0.2",
                    "-c:a",
                    "pcm_s16le",
                    "-y"
                ])
                .arg(&source)
                .status()
                .unwrap()
                .success()
        );
        let original = std::fs::read(&source).unwrap();
        decode_creator_audio(&source, &output, &AtomicBool::new(false)).unwrap();
        let bytes = std::fs::read(&output).unwrap();
        assert_eq!(&bytes[36..40], b"data");
        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 48000);
        assert_eq!(
            u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize,
            bytes.len() - 44
        );
        assert_eq!(std::fs::read(&source).unwrap(), original);
        let canceled = root.join("canceled.wav");
        assert!(decode_creator_audio(&source, &canceled, &AtomicBool::new(true)).is_err());
        assert!(!canceled.exists());
        assert!(decode_creator_audio(&source, &output, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), bytes);
    }
}
