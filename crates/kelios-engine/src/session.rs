use super::*;
use crate::camera_timeline::CameraLayoutTimeline;

pub(super) fn add_manifest_track(
    manifest: &mut ProjectManifest,
    kind: TrackKind,
    path: &std::path::Path,
    root: &std::path::Path,
) -> Result<()> {
    let relative = path.strip_prefix(root).with_context(|| {
        format!(
            "track asset {} is outside project directory {}",
            path.display(),
            root.display()
        )
    })?;
    manifest.add_recording_track(kind, relative.to_string_lossy().replace('\\', "/"));
    if matches!(kind, TrackKind::Microphone | TrackKind::SystemAudio) {
        match std::fs::File::open(path).and_then(|file| {
            let mut reader = std::io::BufReader::new(file);
            summarize_float_wav(&mut reader, DEFAULT_WAVEFORM_POINTS_PER_SECOND)
                .map_err(std::io::Error::other)
        }) {
            Ok(waveform) => manifest.set_track_waveform(kind, waveform),
            Err(error) => tracing::warn!(
                "could not generate {} waveform for {}: {error}",
                kind.display_name(),
                path.display()
            ),
        }
    }
    Ok(())
}

pub(super) fn write_recording_manifest(root: &std::path::Path, manifest: &ProjectManifest) -> Result<()> {
    manifest.validate().context("generated project is invalid")?;
    let temporary = root.join(format!("project.json.{}.tmp", std::process::id()));
    let mut file = std::fs::File::create(&temporary)?;
    std::io::Write::write_all(&mut file, &kelios_project::encode_manifest(manifest)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, root.join("project.json"))?;
    Ok(())
}

/// Starts a recording pipeline for the selected display, window, or region.
///
/// Returns once capture is live (WGC initialized) — the transform and
/// encoder keep running on their own threads.
pub fn start(config: EngineConfig) -> Result<EngineHandle> {
    let stop = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));
    let recording_out_dir = if config.separate_media {
        config.out_dir.join(&config.recording_name)
    } else {
        config.out_dir.clone()
    };
    std::fs::create_dir_all(&recording_out_dir)
        .with_context(|| format!("create_dir_all {}", recording_out_dir.display()))?;

    // Validate encoder availability without silently reducing the selected
    // frame rate on either hardware or software encoding.
    kelios_encode::preflight(&recording_out_dir)?;
    let fps = config.fps.max(1);

    // Capture and every media worker are prewarmed against an armed clock.
    // Timeline zero is released only after the transform has a real frame.
    let bootstrap_epoch = Instant::now();
    let clock = MediaClock::stopped();

    // Capture → transform channel (bounded: backpressure drops oldest).
    let (frame_tx, frame_rx) = bounded::<kelios_capture::CapturedFrame>(4);
    let capture_bounds = config.capture_target.desktop_bounds();
    let capture = kelios_capture::spawn_capture(
        &CaptureConfig {
            fps,
            target: config.capture_target,
            capture_cursor: true,
            output_size: None,
        },
        bootstrap_epoch,
        frame_tx,
        frame_rx.clone(),
        stop.clone(),
    )?;
    let source = capture.source_size;
    info!(
        "engine: capture live at {}x{} @{}fps",
        source.0, source.1, fps
    );

    // Transform → encode channel.
    // Encoding is timeline-critical: unlike source capture, transformed
    // output frames must never be evicted or the saved video runs fast.
    let (enc_tx, enc_rx) = bounded::<EncodedFrame>(2);

    // Zoom state shared between the control thread (writes) and the
    // transform (reads per frame).
    let zoom_state = Arc::new(Mutex::new(ZoomState::new(
        kelios_hotkeys::M0_PRESETS[0].scale,
        config.transition_ms,
        Curve::Cubic,
    )));
    let zoom_status = ZoomStatus {
        active: Arc::new(AtomicBool::new(false)),
        scale: Arc::new(Mutex::new(1.0)),
        preset_id: Arc::new(Mutex::new(String::from("-"))),
    };
    let recording_preview: RecordingPreviewSlot = Arc::new(Mutex::new(None));
    let annotations = AnnotationRuntime::new();
    let interactions = Arc::new(Mutex::new(Vec::new()));

    // Toggle source: global hotkeys or a scripted demo schedule.
    let (toggle_tx, toggle_rx) = bounded::<kelios_hotkeys::HotkeyEvent>(16);
    let toggles = match config.toggles {
        ToggleSource::None => None,
        ToggleSource::Hotkeys => match kelios_hotkeys::spawn_hotkey_thread(toggle_tx, stop.clone())
        {
            Ok(handle) => Some(ToggleControl::Hotkeys(handle)),
            Err(err) => {
                // Don't leak the already-live capture thread.
                let _ = capture.stop();
                return Err(err.context("failed to register global hotkeys"));
            }
        },
        ToggleSource::Demo(schedule) => {
            let join = spawn_demo_thread(schedule, clock.clone(), toggle_tx, stop.clone())?;
            Some(ToggleControl::Demo {
                join,
                stop: stop.clone(),
            })
        }
    };

    // Control thread: preset toggles → zoom state.
    let control_stop = stop.clone();
    let control_zoom = zoom_state.clone();
    let control_status = zoom_status.clone();
    let control_clock = clock.clone();
    let control_join = std::thread::Builder::new()
        .name("kelios-zoom-ctl".into())
        .spawn(move || {
            while !control_stop.load(Ordering::Relaxed) {
                match toggle_rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => {
                        let preset = &kelios_hotkeys::M0_PRESETS[event.preset_index];
                        let now = control_clock.elapsed().as_millis() as u64;
                        let mut zoom = control_zoom.lock().unwrap();
                        // Pressing the active preset's combo zooms out;
                        // pressing a different preset retargets to it.
                        let target =
                            if zoom.target_scale() > 1.0 && zoom.target_scale() == preset.scale {
                                1.0
                            } else {
                                preset.scale
                            };
                        zoom.set_target(target, now as f64);
                        control_status.active.store(target > 1.0, Ordering::Relaxed);
                        *control_status.preset_id.lock().unwrap() = if target > 1.0 {
                            preset.id.to_string()
                        } else {
                            String::from("-")
                        };
                        info!(
                            "zoom toggle: preset={} scale={:.2} on={} (t={now}ms)",
                            preset.id,
                            preset.scale,
                            target > 1.0
                        );
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
        })?;

    // Transform thread. Encoder spawned first so the channel's consumer
    // exists before the transform starts producing.
    let engine_stats = EngineStats {
        frames_captured: capture.stats.frames_captured.clone(),
        frames_encoded: Arc::new(AtomicU64::new(0)),
        frames_dropped_capture: capture.stats.frames_dropped.clone(),
        frames_dropped_transform: Arc::new(AtomicU64::new(0)),
        frames_duplicated: Arc::new(AtomicU64::new(0)),
    };
    // Audio pipeline. Capture threads feed the mixer; a wall-clock-paced
    // writer drains mixed 48 kHz mono into a raw f32le stereo sidecar. Missing
    // device packets become silence, keeping audio locked to the video clock.
    let mut extra_joins: Vec<JoinHandle<()>> = Vec::new();
    let mic_level = kelios_audio::shared_level();
    let system_level = kelios_audio::shared_level();
    let mut audio_tracks = Vec::new();
    let mut mic_stop = None;
    let mut mic_joins = Vec::new();
    let mut voice_processing_health = kelios_audio::VoiceProcessingHealth::default();
    let mut audio_mixer = kelios_audio::Mixer::new(config.audio_system, config.audio_mic);
    audio_mixer.set_input_gains(config.audio_system_gain, config.audio_mic_gain);
    let mixer = Arc::new(Mutex::new(audio_mixer));
    let recording_mixer = Some(mixer.clone());
    let audio_pcm: Option<PathBuf> = {
        extra_joins.extend(kelios_audio::spawn_audio_capture(
            kelios_audio::AudioSources {
                system: config.audio_system,
                mic: false,
                system_device: config.audio_system_device.clone(),
                mic_device: None,
                voice_processing: config.voice_processing,
            },
            mixer.clone(),
            stop.clone(),
            paused.clone(),
            mic_level.clone(),
            system_level.clone(),
        ));
        if config.audio_mic {
            let source_stop = Arc::new(AtomicBool::new(false));
            let microphone_capture = match kelios_audio::spawn_microphone_capture(
                config.audio_mic_device.clone(),
                mixer.clone(),
                source_stop.clone(),
                paused.clone(),
                mic_level.clone(),
                kelios_audio::VoiceProcessing::Off,
            ) {
                Ok(capture) => capture,
                Err(error) => {
                    // Offline-model startup can fail before transform startup.
                    // Do not leave system capture or hotkeys alive.
                    source_stop.store(true, Ordering::Release);
                    stop.store(true, Ordering::Release);
                    if let Some(toggles) = toggles {
                        toggles.stop();
                    }
                    let _ = capture.stop();
                    let _ = control_join.join();
                    for join in extra_joins {
                        let _ = join.join();
                    }
                    return Err(error);
                }
            };
            mic_joins = microphone_capture.joins;
            voice_processing_health = microphone_capture.health;
            mic_stop = Some(source_stop);
        }
        if config.separate_media {
            let system_path = recording_out_dir.join("system-audio.wav");
            let mic_path = recording_out_dir.join("microphone.wav");
            if config.audio_system {
                audio_tracks.push((TrackKind::SystemAudio, system_path.clone()));
            }
            if config.audio_mic {
                audio_tracks.push((TrackKind::Microphone, mic_path.clone()));
            }
            let (writer_mixer, writer_stop, writer_clock, writer_paused) =
                (mixer.clone(), stop.clone(), clock.clone(), paused.clone());
            let write_system = config.audio_system;
            // Keep a timeline-aligned microphone stem ready so the toolbar can
            // enable the microphone after recording has already started.
            let write_mic = true;
            extra_joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-stem-writer".into())
                    .spawn(move || {
                        run_stem_writer(
                            system_path,
                            mic_path,
                            write_system,
                            write_mic,
                            writer_mixer,
                            writer_stop,
                            writer_clock,
                            writer_paused,
                        )
                    })
                    .expect("failed to spawn audio stem writer thread"),
            );
            None
        } else {
            let pcm_path = recording_out_dir.join(format!("{}.pcm", config.recording_name));
            let (writer_mixer, writer_stop, writer_path, writer_clock, writer_paused) = (
                mixer.clone(),
                stop.clone(),
                pcm_path.clone(),
                clock.clone(),
                paused.clone(),
            );
            extra_joins.push(
                std::thread::Builder::new()
                    .name("kelios-audio-writer".into())
                    .spawn(move || {
                        run_audio_writer(
                            writer_path,
                            writer_mixer,
                            writer_stop,
                            writer_clock,
                            writer_paused,
                        )
                    })
                    .expect("failed to spawn audio writer thread"),
            );
            Some(pcm_path)
        }
    };

    // Webcam PiP. The capture thread keeps only the newest pre-scaled
    // frame in the slot; a missing/busy camera logs and records without
    // PiP instead of failing.
    let external_camera = config
        .external_camera
        .as_ref()
        .map(|config| external_camera_feed(config, source, capture_bounds));
    let camera_composition = external_camera
        .as_ref()
        .map(|(_, composition)| *composition);
    let cam_feed: Option<CamFeed> = external_camera.map(|(feed, _)| feed).or_else(|| {
        config.camera.as_ref().and_then(|cfg| {
            let slot: kelios_cam::CamSlot = Arc::new(Mutex::new(None));
            let join = kelios_cam::spawn_camera_capture(
                kelios_cam::CamRequest {
                    device_id: cfg.device_id.clone(),
                    target_width: cfg.pip_width,
                    target_height: (cfg.pip_width * 9 / 16).max(36),
                    mirror: cfg.mirror,
                    prefer_encoded: cfg.prefer_encoded,
                },
                slot.clone(),
                stop.clone(),
            )?;
            extra_joins.push(join);
            Some(CamFeed {
                slot,
                placement: CameraPlacement::Corner(cfg.position),
                pip_width: None,
                shape: CameraShape::Rectangle,
            })
        })
    });

    let camera_feed = Arc::new(Mutex::new(cam_feed.clone()));
    let camera_track = if config.separate_media {
        cam_feed.as_ref().and_then(|_| {
            match spawn_camera_track(
                camera_feed.clone(),
                recording_out_dir.clone(),
                config.format,
                fps,
                clock.clone(),
                stop.clone(),
                paused.clone(),
            ) {
                Ok(handle) => Some(handle),
                Err(err) => {
                    tracing::warn!("camera track unavailable: {err:#}");
                    None
                }
            }
        })
    } else {
        None
    };
    let camera_mask = cam_feed
        .as_ref()
        .filter(|feed| feed.shape == CameraShape::Circle)
        .map(|_| VisualMask::Circle)
        .unwrap_or_default();
    let camera_layout_timeline = camera_composition.map(|composition| {
        CameraLayoutTimeline::new(source, capture_bounds, camera_mask, composition)
    });

    let encoder = kelios_encode::spawn_encoder(
        EncodeConfig {
            width: source.0,
            height: source.1,
            fps,
            out_dir: recording_out_dir.clone(),
            recording_name: if config.separate_media {
                String::from("screen")
            } else {
                config.recording_name.clone()
            },
            format: config.format,
            audio_pcm: audio_pcm.clone(),
        },
        enc_rx,
    );

    let transform_stats = engine_stats.clone();
    let transform_zoom = zoom_state.clone();
    let transform_status_scale = zoom_status.scale.clone();
    let transform_cursor = capture.cursor.clone();
    let transform_clicks = capture.clicks.clone();
    let transform_keyboard_activity = capture.keyboard_activity_ms.clone();
    let transform_interactions = interactions.clone();
    let transform_camera_feed = camera_feed.clone();
    let camera_enabled = Arc::new(AtomicBool::new(cam_feed.is_some()));
    let transform_camera_enabled = camera_enabled.clone();
    let composite_camera = !config.separate_media;
    let transform_stop = stop.clone();
    let transform_clock = clock.clone();
    let transform_paused = paused.clone();
    let pipeline_failure = Arc::new(Mutex::new(None));
    let transform_failure = pipeline_failure.clone();
    let live_preview_enabled = Arc::new(AtomicBool::new(config.live_preview));
    let transform_preview = Some((recording_preview.clone(), live_preview_enabled.clone()));
    let transform_annotations = annotations.scene.clone();
    let transform_annotation_view_box = annotations.view_box.clone();
    let burn_annotations = !config.separate_media;
    let burn_pointer = !config.auto_zoom.enabled;
    let cursor_size_percent = config.cursor_size_percent.clamp(
        kelios_project::MIN_CURSOR_SIZE_PERCENT,
        kelios_project::MAX_CURSOR_SIZE_PERCENT,
    );
    let transform_follow = FollowParams {
        smoothing: config.follow_smoothing,
        dead_zone_px: config.dead_zone_px,
    };
    let (startup_ready_tx, startup_ready_rx) = std::sync::mpsc::sync_channel(1);
    let transform_join = std::thread::Builder::new()
        .name("kelios-transform".into())
        .spawn(move || {
            let result = run_transform(
                transform_clock,
                startup_ready_tx,
                frame_rx,
                enc_tx,
                transform_stop,
                transform_paused,
                transform_stats,
                transform_zoom,
                transform_status_scale,
                transform_cursor,
                transform_clicks,
                transform_keyboard_activity,
                transform_interactions,
                transform_camera_feed,
                transform_camera_enabled,
                composite_camera,
                transform_follow,
                source,
                fps,
                transform_preview,
                transform_annotations,
                transform_annotation_view_box,
                burn_annotations,
                burn_pointer,
                cursor_size_percent,
            );
            // Transform failures are logged; the encoder still gets a clean
            // channel close so the recording finalizes with what was made.
            if let Err(err) = result {
                let message = format!("transform thread failed: {err:#}");
                *transform_failure.lock().unwrap() = Some(message.clone());
                tracing::error!("{message}");
            }
        })?;

    let startup_result = encoder
        .wait_until_ready(Duration::from_secs(10))
        .map_err(|error| format!("video encoder did not become ready: {error:#}"))
        .and_then(|_| {
            startup_ready_rx
                .recv_timeout(Duration::from_secs(10))
                .map_err(|error| format!("video pipeline did not become ready: {error}"))
                .and_then(|result| result)
        });
    if let Err(message) = startup_result {
        if let Some(microphone_stop) = mic_stop.take() {
            microphone_stop.store(true, Ordering::Release);
        }
        stop.store(true, Ordering::Release);
        if let Some(toggles) = toggles {
            toggles.stop();
        }
        let _ = capture.stop();
        let _ = transform_join.join();
        let _ = control_join.join();
        for join in extra_joins {
            let _ = join.join();
        }
        for join in mic_joins {
            let _ = join.join();
        }
        if let Some(camera) = camera_track {
            let _ = camera.join();
        }
        let _ = encoder.finalize();
        return Err(anyhow::Error::msg(message));
    }

    // Discard pre-roll captured while native devices and GPU state warmed up.
    // The first scheduled video frame, audio block, pointer event, and camera
    // frame now share one exact origin.
    mixer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear_queued();
    capture.clicks.lock().unwrap().clear();
    capture.keyboard_activity_ms.store(0, Ordering::Release);
    interactions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let epoch = clock.start();

    let mut joins = vec![control_join, transform_join];
    joins.extend(extra_joins);
    Ok(EngineHandle {
        stats: engine_stats,
        zoom: zoom_status,
        zoom_state,
        mic_level,
        system_level,
        fps,
        preview: recording_preview,
        live_preview_enabled,
        annotations,
        interactions,
        auto_zoom: config.auto_zoom,
        cursor_size_percent,
        epoch,
        clock,
        paused,
        capture: Some(capture),
        encoder: Some(encoder),
        pipeline_failure,
        audio_mixer: recording_mixer,
        audio_mic_enabled: config.audio_mic,
        audio_mic_device: config.audio_mic_device,
        voice_processing: config.voice_processing,
        noise_suppression: config.noise_suppression,
        voice_processing_health,
        mic_stop,
        mic_joins,
        audio_system_enabled: config.audio_system,
        camera_enabled,
        camera_feed,
        source_size: source,
        capture_bounds,
        recording_format: config.format,
        camera_track,
        camera_mask,
        camera_composition,
        camera_layout_timeline,
        separate_media: config.separate_media,
        project_dir: config.separate_media.then_some(recording_out_dir),
        audio_tracks,
        toggles,
        stop,
        joins,
    })
}
