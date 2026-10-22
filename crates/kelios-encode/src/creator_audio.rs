//! Streaming decode to the canonical float32/stereo/48kHz WAV required by the
//! offline suppressors. No input changes, full-file allocation or shell calls.
use super::*;
use std::io::{Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
pub fn decode_creator_audio(source: &Path, destination: &Path, cancel: &AtomicBool) -> Result<()> {
    decode_creator_audio_filtered(source, destination, cancel, None, 2)
}

/// Standalone, zero-based PCM16 WAV of a selected voice clip, as edited.
pub fn export_voice_clip(source:&Path,destination:&Path,clip:&kelios_project::TimelineClip,ticks:u32,track_muted:bool,cancel:&AtomicBool)->Result<()> {
    export_selected_clip(source,destination,clip,ticks,track_muted,cancel,1)
}

/// Standalone stereo PCM16 WAV of imported or generated audio, as edited.
pub fn export_audio_clip(source:&Path,destination:&Path,clip:&kelios_project::TimelineClip,ticks:u32,track_muted:bool,cancel:&AtomicBool)->Result<()> {
    export_selected_clip(source,destination,clip,ticks,track_muted,cancel,2)
}

fn export_selected_clip(source:&Path,destination:&Path,clip:&kelios_project::TimelineClip,ticks:u32,track_muted:bool,cancel:&AtomicBool,channels:u16)->Result<()> {
    if ticks==0 || clip.duration_ticks==0 || clip.source_duration_ticks()==0 {bail!("Invalid voice clip timing.");}
    let clock=f64::from(ticks);let duration=clip.duration_ticks as f64/clock;
    let start=clip.source_start_ticks as f64/clock;let span=clip.source_duration_ticks() as f64/clock;
    let mut rate=span/duration;let mut tempo=String::new();
    while rate>2.0 {tempo.push_str(",atempo=2.0");rate/=2.0;}
    while rate<0.5 {tempo.push_str(",atempo=0.5");rate/=0.5;}
    tempo.push_str(&format!(",atempo={rate:.9}"));
    let gain=if track_muted || clip.audio.muted {0.0}else{f64::from(clip.audio.gain_milli)/1000.0};
    let mut filter=format!("atrim=start={start:.9}:duration={span:.9},asetpts=PTS-STARTPTS{tempo},asetpts=N/SR/TB,volume={gain:.6}");
    let fade_in=clip.audio.fade_in_ticks as f64/clock;let fade_out=clip.audio.fade_out_ticks as f64/clock;
    if fade_in>0.0 {filter.push_str(&format!(",afade=t=in:st=0:d={fade_in:.9}"));}
    if fade_out>0.0 {filter.push_str(&format!(",afade=t=out:st={:.9}:d={fade_out:.9}",(duration-fade_out).max(0.0)));}
    filter.push_str(&format!(",aresample=48000,apad,atrim=end_sample={}",(duration*48000.0).round() as u64));
    decode_creator_audio_filtered(source,destination,cancel,Some(&filter),channels)
}

/// Fit spoken audio into a caption window without changing pitch or silently
/// dropping words. Use only the necessary pitch-preserving tempo increase,
/// capped at 20%; shorter speech keeps its natural speed with silence padding.
pub fn caption_voice_fit_rate(natural_seconds:f64,caption_seconds:f64)->Result<f64> {
    if !natural_seconds.is_finite() || natural_seconds<=0.0 || !caption_seconds.is_finite() || !(0.01..=600.0).contains(&caption_seconds) {
        bail!("Invalid voice or caption duration.");
    }
    let rate=(natural_seconds/caption_seconds).max(1.0);
    if rate>1.2 {
        bail!("This caption needs more time: {:.1}s of speech for {:.1}s. It won’t fit within the gentle 20% speed-up limit. Extend the caption or shorten its text. Nothing was added.",natural_seconds,caption_seconds);
    }
    Ok(rate)
}

pub fn fit_caption_voice(
    source: &Path,
    destination: &Path,
    seconds: f64,
    cancel: &AtomicBool,
) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        bail!("Voice creation canceled.");
    }
    if !seconds.is_finite() || !(0.01..=600.0).contains(&seconds) {
        bail!("Invalid caption duration.");
    }
    let probe = probe_media(source)?;
    if !probe.has_audio || !probe.duration_s.is_finite() || probe.duration_s <= 0.0 {
        bail!("Invalid generated voice.");
    }
    let speed=caption_voice_fit_rate(probe.duration_s,seconds)?;
    let samples = (seconds * 48000.0).ceil() as u64;
    let filter = format!("aresample=48000,atempo={speed:.9},apad,atrim=end_sample={samples}");
    decode_creator_audio_filtered(source, destination, cancel, Some(&filter), 1)
}

fn decode_creator_audio_filtered(
    source: &Path,
    destination: &Path,
    cancel: &AtomicBool,
    filter: Option<&str>,
    channels:u16,
) -> Result<()> {
    let speech = filter.is_some();
    let block = if speech { 2u64 } else { 4u64 } * u64::from(channels);
    if cancel.load(Ordering::Acquire) || source == destination || destination.exists() {
        bail!("invalid or canceled audio decode");
    }
    let mut command = ffmpeg_command();
    command.args(["-v", "error", "-nostdin", "-i"]).arg(source);
    if let Some(filter) = filter {
        command.args(["-af", filter]);
    }
    let mut child = command
        .args([
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            &channels.to_string(),
            "-ar",
            "48000",
            "-f",
            if speech { "s16le" } else { "f32le" },
            "pipe:1",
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
            if size == 0 || size % block != 0 {
                bail!("incomplete decoded audio");
            }
            let mut header = Vec::with_capacity(44);
            header.extend_from_slice(b"RIFF");
            header.extend_from_slice(&(size as u32 + 36).to_le_bytes());
            header.extend_from_slice(b"WAVEfmt ");
            header.extend_from_slice(&16u32.to_le_bytes());
            header.extend_from_slice(&(if speech { 1u16 } else { 3u16 }).to_le_bytes());
            header.extend_from_slice(&channels.to_le_bytes());
            header.extend_from_slice(&48000u32.to_le_bytes());
            header.extend_from_slice(&(48000 * block as u32).to_le_bytes());
            header.extend_from_slice(&(block as u16).to_le_bytes());
            header.extend_from_slice(&(if speech { 16u16 } else { 32u16 }).to_le_bytes());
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
    fn imported_compressed_audio_export_keeps_stereo_and_selected_source_window() {
        let dir=tempfile::tempdir().unwrap();
        for (extension,codec) in [("mp3","libmp3lame"),("flac","flac")] {
            let source=dir.path().join(format!("imported.{extension}"));
            assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i",
                "aevalsrc=if(lt(t\\,1)\\,0.2*sin(2*PI*440*t)\\,0.2*sin(2*PI*880*t))|0.1*sin(2*PI*220*t):s=48000:d=3",
                "-c:a",codec]).arg(&source).status().unwrap().success());
            let original=std::fs::read(&source).unwrap();
            let mut project=kelios_project::ProjectManifest::new("audio-export",3.0,30);
            project.assets.push(kelios_project::ProjectAsset{id:"audio".into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated:false,relative_path:format!("imported.{extension}"),duration_ticks:3_000_000,waveform:None});
            project.apply_edit(kelios_project::EditOperation::AddAssetToTimeline{asset_id:"audio".into(),timeline_start_ticks:0,as_element:false}).unwrap();
            let id=project.tracks.iter().flat_map(|track|&track.clips).next().unwrap().id.clone();
            project.apply_edit(kelios_project::EditOperation::TrimStart{clip_id:id.clone(),delta_ticks:1_000_000}).unwrap();
            project.apply_edit(kelios_project::EditOperation::TrimEnd{clip_id:id,delta_ticks:1_200_000}).unwrap();
            let clip=project.tracks.iter().flat_map(|track|&track.clips).next().unwrap();
            let output=dir.path().join(format!("{extension}-export.wav"));
            export_audio_clip(&source,&output,clip,1_000_000,false,&AtomicBool::new(false)).unwrap();
            let bytes=std::fs::read(&output).unwrap();
            assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()),2);
            assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()),48000);
            assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()),16);
            assert_eq!(bytes.len(),44+38_400*4);
            let samples=bytes[44..].chunks_exact(4).map(|frame|[
                i16::from_le_bytes([frame[0],frame[1]]),i16::from_le_bytes([frame[2],frame[3]])
            ]).collect::<Vec<_>>();
            // The trim must take the 880 Hz second section, not the 440 Hz intro.
            let crossings=|channel:usize|samples[12_000..26_400].windows(2).filter(|pair|pair[0][channel]<=0 && pair[1][channel]>0).count();
            assert!((261..=267).contains(&crossings(0)),"{extension}: selected left-channel source window");
            assert!((63..=69).contains(&crossings(1)),"{extension}: distinct right channel retained");
            assert_eq!(std::fs::read(&source).unwrap(),original);
        }
    }
    #[test]
    fn selected_voice_export_applies_trim_tempo_gain_fades_and_mute() {
        let dir=std::env::temp_dir().join(format!("kelios-voice-export-test-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&dir).unwrap();
        let source=dir.join("source.wav");
        assert!(ffmpeg_command().args(["-v","error","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=3","-c:a","pcm_s16le"]).arg(&source).status().unwrap().success());
        let original=std::fs::read(&source).unwrap();
        let mut project=kelios_project::ProjectManifest::new("voice-export",3.0,30);
        project.assets.push(kelios_project::ProjectAsset{id:"voice".into(),kind:kelios_project::AssetKind::Audio,display_name:None,is_element:false,generated:true,relative_path:"voice.wav".into(),duration_ticks:3_000_000,waveform:None});
        project.apply_edit(kelios_project::EditOperation::AddAssetToTimeline{asset_id:"voice".into(),timeline_start_ticks:0,as_element:false}).unwrap();
        let mut clip=project.tracks.iter().flat_map(|track|&track.clips).next().unwrap().clone();
        clip.timeline_start_ticks=9_000_000;clip.source_start_ticks=1_000_000;clip.source_duration_ticks=Some(1_000_000);clip.duration_ticks=500_000;clip.speed_milli=2000;
        clip.audio.gain_milli=500;clip.audio.fade_in_ticks=100_000;clip.audio.fade_out_ticks=100_000;
        let output=dir.join("export.wav");export_voice_clip(&source,&output,&clip,1_000_000,false,&AtomicBool::new(false)).unwrap();
        let bytes=std::fs::read(&output).unwrap();assert_eq!(&bytes[..4],b"RIFF");
        let samples=bytes[44..].chunks_exact(2).map(|s|i16::from_le_bytes([s[0],s[1]]) as f64).collect::<Vec<_>>();
        assert!((samples.len() as i64-24000).abs()<=1);
        let rms=|values:&[f64]|(values.iter().map(|v|v*v).sum::<f64>()/values.len() as f64).sqrt();
        let middle=rms(&samples[9600..14400]);assert!((1000.0..1600.0).contains(&middle));
        assert!(rms(&samples[..480])<middle*0.2);assert!(rms(&samples[samples.len()-480..])<middle*0.2);
        let muted=dir.join("muted.wav");export_voice_clip(&source,&muted,&clip,1_000_000,true,&AtomicBool::new(false)).unwrap();
        assert!(std::fs::read(&muted).unwrap()[44..].iter().all(|b|*b==0));
        let canceled=dir.join("canceled.wav");assert!(export_voice_clip(&source,&canceled,&clip,1_000_000,false,&AtomicBool::new(true)).is_err());assert!(!canceled.exists());
        let saved=std::fs::read(&output).unwrap();assert!(export_voice_clip(&source,&output,&clip,1_000_000,false,&AtomicBool::new(false)).is_err());assert_eq!(std::fs::read(&output).unwrap(),saved);
        assert_eq!(std::fs::read(&source).unwrap(),original);std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn gentle_fitting_uses_exact_fractional_rates_and_never_exceeds_twenty_percent() {
        assert_eq!(caption_voice_fit_rate(3.0,4.0).unwrap(),1.0);
        assert!((caption_voice_fit_rate(4.4,4.0).unwrap()-1.1).abs()<1e-9);
        assert!((caption_voice_fit_rate(5.1,4.366).unwrap()-1.1681172698).abs()<1e-9);
        assert_eq!(caption_voice_fit_rate(6.0,5.0).unwrap(),1.2);
        for natural in [6.01,9.5,10.0,14.5] {assert!(caption_voice_fit_rate(natural,5.0).is_err());}
        for (natural,caption) in [(f64::NAN,5.0),(5.0,f64::INFINITY),(5.0,0.0),(-1.0,5.0)] {assert!(caption_voice_fit_rate(natural,caption).is_err());}
    }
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
        assert!(ffmpeg_command()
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
            .success());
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
        let padded = root.join("padded.wav");
        fit_caption_voice(&source, &padded, 0.4, &AtomicBool::new(false)).unwrap();
        let fitted = std::fs::read(&padded).unwrap();
        assert_eq!(u16::from_le_bytes(fitted[20..22].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(fitted[22..24].try_into().unwrap()), 1);
        assert_eq!(fitted.len(), 44 + 19200 * 2);
        assert!((probe_media(&padded).unwrap().duration_s - 0.4).abs() < 1.0 / 48000.0);
        let faster = root.join("faster.wav");
        let gentle=root.join("gentle.wav");
        fit_caption_voice(&source,&gentle,0.18,&AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&gentle).unwrap().len(),44+8640*2);
        assert!((probe_media(&gentle).unwrap().duration_s-0.18).abs()<1.0/48000.0);
        assert!(fit_caption_voice(&source, &faster, 0.15, &AtomicBool::new(false)).unwrap_err().to_string().contains("needs more time"));
        assert!(!faster.exists());
        let too_short = root.join("too-short.wav");
        assert!(
            fit_caption_voice(&source, &too_short, 0.05, &AtomicBool::new(false))
                .unwrap_err()
                .to_string()
                .contains("needs more time")
        );
        assert!(!too_short.exists());
        assert!(fit_caption_voice(&source, &padded, 0.4, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read(&padded).unwrap(), fitted);
        let canceled = root.join("canceled.wav");
        assert!(decode_creator_audio(&source, &canceled, &AtomicBool::new(true)).is_err());
        assert!(!canceled.exists());
        assert!(decode_creator_audio(&source, &output, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), bytes);
    }
}
