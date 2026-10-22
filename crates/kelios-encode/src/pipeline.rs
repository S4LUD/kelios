use super::*;

/// Spawns the encoder thread. The recording is finalized when the frame
/// channel closes (all senders dropped) or the thread receives an invalid
/// frame; results are delivered through the returned handle.
pub fn spawn_encoder(config: EncodeConfig, rx: Receiver<EncodedFrame>) -> EncoderHandle {
    let (result_tx, result_rx) = crossbeam_channel::bounded(1);
    let (ready_tx, ready_rx) = crossbeam_channel::bounded(1);
    let failure = Arc::new(std::sync::Mutex::new(None));
    let thread_failure = failure.clone();
    let join = thread::Builder::new()
        .name("kelios-encode".into())
        .spawn(move || {
            let result = run_encoder(&config, rx, &ready_tx);
            if let Err(err) = &result {
                *thread_failure.lock().unwrap() = Some(format!("{err:#}"));
                let _ = ready_tx.try_send(Err(format!("{err:#}")));
            }
            let _ = result_tx.send(result);
        })
        .expect("failed to spawn encoder thread");
    EncoderHandle {
        result_rx,
        ready_rx,
        failure,
        join: Some(join),
    }
}

fn run_encoder(
    config: &EncodeConfig,
    rx: Receiver<EncodedFrame>,
    ready: &crossbeam_channel::Sender<std::result::Result<(), String>>,
) -> Result<RecordingOutput> {
    if config.width == 0 || config.height == 0 || config.fps == 0 {
        bail!("encoder dimensions and frame rate must be non-zero");
    }
    std::fs::create_dir_all(&config.out_dir)
        .with_context(|| format!("create_dir_all {}", config.out_dir.display()))?;
    let mkv_path = config.out_dir.join(format!(
        "{}.{}",
        config.recording_name,
        if config.format == OutputFormat::Webm {
            "webm"
        } else {
            "mkv"
        }
    ));
    let mp4_path = config
        .out_dir
        .join(format!("{}.mp4", config.recording_name));
    let backend = if config.format == OutputFormat::Webm {
        Backend::Vp9Alpha
    } else {
        probe_backend()
    };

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
        Backend::Vp9Alpha => {
            args.extend([
                "-c:v".into(),
                "libvpx-vp9".into(),
                "-deadline".into(),
                "realtime".into(),
                "-cpu-used".into(),
                "6".into(),
                "-lossless".into(),
                "1".into(),
                "-auto-alt-ref".into(),
                "0".into(),
                "-row-mt".into(),
                "1".into(),
                "-threads".into(),
                "2".into(),
            ]);
        }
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
    if !config.width.is_multiple_of(2) || !config.height.is_multiple_of(2) {
        let pad = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
        if let Some(index) = args.iter().position(|arg| arg == "-vf") {
            args[index + 1].push(',');
            args[index + 1].push_str(pad);
        } else {
            args.extend(["-vf".into(), pad.into()]);
        }
    }
    args.extend([
        "-pix_fmt".into(),
        if backend == Backend::Vp9Alpha {
            "yuva420p".into()
        } else {
            "yuv420p".into()
        },
    ]);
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
    if backend != Backend::Vp9Alpha {
        args.extend([
        "-bsf:v".into(),
        "h264_metadata=colour_primaries=1:transfer_characteristics=1:matrix_coefficients=1:video_full_range_flag=0".into(),
    ]);
    }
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
    let _ = ready.send(Ok(()));
    let mut frames_written: u64 = 0;
    let started = Instant::now();

    for frame in rx {
        if frame.data.len() != expected {
            let _ = child.kill();
            drop(stdin);
            let _ = child.wait();
            bail!("frame size mismatch fed to encoder");
        }
        if frames_written.is_multiple_of(config.fps.max(1) as u64 * 5) {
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
        OutputFormat::Webm => (mkv_path, OutputFormat::Webm, false),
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
