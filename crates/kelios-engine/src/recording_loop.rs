use super::*;

#[path = "recording_loop/camera.rs"]
mod camera;
#[path = "recording_loop/demo.rs"]
mod demo;
#[path = "recording_loop/interactions.rs"]
mod interactions;
#[path = "recording_loop/preview.rs"]
mod preview;

pub(super) use demo::spawn_demo_thread;
use interactions::{
    RecordingDragButtons, normalized_interaction_position, push_interaction, recorded_cursor,
    typing_interaction_position,
};
use preview::make_native_recording_preview;
pub(super) use preview::make_recording_preview;

pub(super) const NANOS_PER_SECOND: u128 = 1_000_000_000;

pub(super) fn frame_count_for_duration(elapsed: Duration, fps: u32) -> u64 {
    let count = elapsed.as_nanos() * fps.max(1) as u128 / NANOS_PER_SECOND;
    count.min(u64::MAX as u128) as u64
}

pub(super) fn frame_duration(ordinal: u64, fps: u32) -> Duration {
    let nanos = ordinal as u128 * NANOS_PER_SECOND / fps.max(1) as u128;
    Duration::from_nanos(nanos.min(u64::MAX as u128) as u64)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_transform(
    clock: MediaClock,
    startup_ready: std::sync::mpsc::SyncSender<std::result::Result<(), String>>,
    frame_rx: Receiver<kelios_capture::CapturedFrame>,
    enc_tx: Sender<EncodedFrame>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    stats: EngineStats,
    zoom_state: Arc<Mutex<ZoomState>>,
    status_scale: Arc<Mutex<f32>>,
    cursor: Arc<Mutex<CursorSample>>,
    clicks: kelios_capture::ClickQueue,
    keyboard_activity_ms: Arc<AtomicU64>,
    interactions: Arc<Mutex<Vec<kelios_project::InteractionEvent>>>,
    cam: SharedCamFeed,
    camera_enabled: Arc<AtomicBool>,
    composite_camera: bool,
    follow: FollowParams,
    source: (u32, u32),
    source_fps: u32,
    preview: Option<(RecordingPreviewSlot, Arc<AtomicBool>)>,
    annotations: SharedAnnotationScene,
    annotation_view_box: SharedAnnotationViewBox,
    burn_annotations: bool,
    burn_pointer: bool,
    cursor_size_percent: u16,
) -> Result<()> {
    let mut transformer = match transform::WgpuTransformer::new(source.0, source.1) {
        Ok(transformer) => transformer,
        Err(error) => {
            let _ = startup_ready.send(Err(format!(
                "could not initialize video transform: {error:#}"
            )));
            return Err(error);
        }
    };
    let (src_w, src_h) = (source.0 as f32, source.1 as f32);
    let mut focus = kelios_focus::Vec2::new(src_w * 0.5, src_h * 0.5);
    let mut last_advance_ms: Option<u64> = None;
    let mut pip_current = kelios_focus::PipCorner::BottomRight;
    let mut prepared_cam: Option<kelios_cam::CamFrame> = None;
    let mut ripples: Vec<kelios_capture::ClickEvent> = Vec::new();

    // Constant-fps output: WGC is change-driven (a static screen produces no
    // frames), so the transform paces emissions at exactly `fps` and
    // duplicates the latest captured frame when nothing new arrived. Without
    // this the video timeline would compress on idle stretches.
    let mut last_frame: Option<kelios_capture::CapturedFrame> = None;
    let mut frames_emitted = 0u64;
    let mut fresh_since_emit = false;
    let mut source_disconnected = false;
    let mut preview_sequence = 0u64;
    let mut last_preview_ms = 0u64;
    let mut last_interaction_position: Option<(u16, u16)> = None;
    let mut last_cursor_appearance = None;

    // WGC and the cursor sampler run during startup, but no timeline consumer
    // advances yet. Keep only the newest captured frame so timeline zero never
    // contains duplicated initialization time.
    while last_frame.is_none() {
        match frame_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(frame) => {
                last_frame = Some(frame);
                while let Ok(newer) = frame_rx.try_recv() {
                    last_frame = Some(newer);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if stop.load(Ordering::Relaxed) {
                    let _ = startup_ready.send(Err(String::from(
                        "recording stopped before the first video frame",
                    )));
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                let message = String::from("screen capture ended before the first video frame");
                let _ = startup_ready.send(Err(message.clone()));
                return Err(anyhow::Error::msg(message));
            }
        }
    }
    let _ = startup_ready.send(Ok(()));
    while !clock.is_started() {
        match frame_rx.recv_timeout(Duration::from_millis(5)) {
            Ok(frame) => {
                last_frame = Some(frame);
                while let Ok(newer) = frame_rx.try_recv() {
                    last_frame = Some(newer);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
    let mut last_keyboard_activity_ms = keyboard_activity_ms.load(Ordering::Acquire);
    let mut drag_buttons = RecordingDragButtons::default();

    loop {
        if paused.load(Ordering::Acquire) {
            if let Some(kind) = drag_buttons.update(cursor.lock().unwrap().primary_down, true) {
                let position = last_interaction_position.unwrap_or((5000, 5000));
                push_interaction(
                    &interactions,
                    kelios_project::InteractionEvent {
                        at_ticks: clock.elapsed().as_micros() as u64,
                        kind,
                        x: position.0,
                        y: position.1,
                        cursor: kelios_project::CursorAppearance::Arrow,
                    },
                );
            }
            match frame_rx.recv_timeout(Duration::from_millis(25)) {
                Ok(frame) => last_frame = Some(frame),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => source_disconnected = true,
            }
            clicks.lock().unwrap().clear();
            last_keyboard_activity_ms = keyboard_activity_ms.load(Ordering::Acquire);
            if stop.load(Ordering::Relaxed) || source_disconnected {
                break;
            }
            continue;
        }
        let timeout =
            frame_duration(frames_emitted + 1, source_fps).saturating_sub(clock.elapsed());
        match frame_rx.recv_timeout(timeout) {
            Ok(frame) => {
                fresh_since_emit = true;
                last_frame = Some(frame);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                source_disconnected = true;
            }
        }

        let due = frame_count_for_duration(clock.elapsed(), source_fps);
        if due <= frames_emitted || last_frame.is_none() {
            if stop.load(Ordering::Relaxed) || source_disconnected {
                break;
            }
            continue;
        }
        // One transform represents the freshest content. If processing was
        // delayed, duplicate that result for every missing presentation slot
        // so CFR duration remains tied to wall time instead of running fast.
        let emit_count = due - frames_emitted;

        let now = clock.elapsed().as_millis() as u64;

        // Follow: advance toward the latest cursor sample once per emission.
        // The focus keeps converging toward the last known cursor position
        // even while the mouse is idle (no fresh samples arrive), and the
        // step's dt is emit-to-emit time — deriving it from cursor-sample
        // timestamps caused freeze-while-idle then snap-on-move stutter.
        // Acquire activity before its geometry snapshot: the cursor worker
        // publishes geometry before the Release timestamp. Never consume a
        // new keyboard event with a sample copied before that publication.
        let keyboard_ms = keyboard_activity_ms.load(Ordering::Acquire);
        let sample = *cursor.lock().unwrap();
        if let Some(kind) = drag_buttons.update(sample.primary_down, false) {
            let press = (kind == kelios_project::InteractionKind::PointerDown)
                .then(|| {
                    clicks
                        .lock()
                        .unwrap()
                        .iter()
                        .rev()
                        .find(|click| !click.right)
                        .copied()
                })
                .flatten();
            let position = press.map_or_else(
                || normalized_interaction_position(sample.x, sample.y, source),
                |click| normalized_interaction_position(click.x, click.y, source),
            );
            push_interaction(
                &interactions,
                kelios_project::InteractionEvent {
                    at_ticks: now.saturating_mul(1_000),
                    kind,
                    x: position.0,
                    y: position.1,
                    cursor: recorded_cursor(sample.kind),
                },
            );
        }
        if sample.updated_ms > 0 {
            let position = normalized_interaction_position(sample.x, sample.y, source);
            let appearance = recorded_cursor(sample.kind);
            // This loop is paced by output presentation frames. Persist its
            // latest cursor sample whenever that frame observes a change,
            // giving the editor/exporter frame-rate motion data without
            // accumulating redundant samples while the pointer is idle.
            let moved = last_interaction_position != Some(position);
            if moved || last_cursor_appearance != Some(appearance) {
                push_interaction(
                    &interactions,
                    kelios_project::InteractionEvent {
                        at_ticks: now.saturating_mul(1_000),
                        kind: kelios_project::InteractionKind::CursorMove,
                        x: position.0,
                        y: position.1,
                        cursor: appearance,
                    },
                );
                last_interaction_position = Some(position);
                last_cursor_appearance = Some(appearance);
            }
        }
        if keyboard_ms > last_keyboard_activity_ms {
            if let Some((kind, position)) = typing_interaction_position(&sample, source) {
                push_interaction(
                    &interactions,
                    kelios_project::InteractionEvent {
                        at_ticks: now.saturating_mul(1_000),
                        kind,
                        x: position.0,
                        y: position.1,
                        cursor: recorded_cursor(sample.kind),
                    },
                );
            }
            last_keyboard_activity_ms = keyboard_ms;
        }
        if burn_pointer && sample.updated_ms > 0 {
            let dt = match last_advance_ms {
                Some(prev) => now.saturating_sub(prev).clamp(1, 100) as f32,
                None => 16.0,
            };
            focus = advance_follow(
                focus,
                kelios_focus::Vec2::new(sample.x, sample.y),
                follow,
                dt,
            );
            last_advance_ms = Some(now);
        }

        let scale = zoom_state.lock().unwrap().scale_at(now as f64);
        *status_scale.lock().unwrap() = scale;
        let crop = crop_rect(src_w, src_h, focus, scale);
        update_annotation_view_box(&annotation_view_box, source, crop);

        let frame = last_frame.as_ref().unwrap();
        // Fast path: no zoom → pass the captured frame straight through.
        let mut out = if crop.w >= src_w && crop.h >= src_h {
            frame.data.clone()
        } else {
            transformer.process(&frame.data, crop)?
        };
        camera::overlay_camera(
            &mut out,
            source,
            focus,
            &cam,
            &camera_enabled,
            composite_camera,
            &mut prepared_cam,
            &mut pip_current,
        );
        // Annotations live in source-relative coordinates, so they remain
        // aligned while cursor-focused zoom changes the output crop.
        if burn_annotations {
            overlay_annotations(&mut out, source.0, source.1, crop, &annotations);
        }
        // Crisp cursor overlay (reference behavior): capture hides the OS
        // cursor, so this vector arrow — scaled with the zoom — is the only
        // cursor in the recording. Skipped until the first cursor sample.
        if burn_pointer && sample.updated_ms > 0 {
            // The overlay is drawn at the raw sample: the cursor is the
            // truth and must sit exactly on the real mouse. Only the camera
            // (the crop rect, via `focus` above) trails with a delay.
            let pos = cursor_output_pos(
                src_w,
                src_h,
                crop,
                kelios_focus::Vec2::new(sample.x, sample.y),
            );
            transform::overlay_cursor(
                &mut out,
                source.0,
                source.1,
                pos.x,
                pos.y,
                scale,
                sample.pixel_scale,
                sample.kind,
                cursor_size_percent,
            );
        }
        // Click ripples: drain new presses, drop expired ones, draw the
        // rest. Positions are source-space (glued to the content) and map
        // through the current crop, so rings track correctly while zoomed.
        {
            let mut q = clicks.lock().unwrap();
            while let Some(mut e) = q.pop_front() {
                // Capture timestamps use wall time; normalize new clicks to
                // the pause-aware media clock before adding them to output.
                e.pressed_ms = now;
                let position = normalized_interaction_position(e.x, e.y, source);
                push_interaction(
                    &interactions,
                    kelios_project::InteractionEvent {
                        at_ticks: now.saturating_mul(1_000),
                        kind: kelios_project::InteractionKind::Click,
                        x: position.0,
                        y: position.1,
                        cursor: recorded_cursor(sample.kind),
                    },
                );
                if now.saturating_sub(e.pressed_ms) <= transform::RIPPLE_DURATION_MS {
                    ripples.push(e);
                }
            }
        }
        ripples.retain(|e| now.saturating_sub(e.pressed_ms) <= transform::RIPPLE_DURATION_MS);
        if burn_pointer {
            for e in &ripples {
                let rp = cursor_output_pos(src_w, src_h, crop, kelios_focus::Vec2::new(e.x, e.y));
                let progress =
                    now.saturating_sub(e.pressed_ms) as f32 / transform::RIPPLE_DURATION_MS as f32;
                transform::overlay_ripple(&mut out, source.0, source.1, rp.x, rp.y, progress);
            }
        }
        // Monitoring is deliberately capped independently from recording.
        // This keeps binary IPC and canvas uploads bounded while displaying
        // the exact composited frame that is about to enter the encoder.
        if let Some((preview, enabled)) = preview.as_ref()
            && enabled.load(Ordering::Acquire)
            && (cfg!(windows) || preview_sequence == 0 || now.saturating_sub(last_preview_ms) >= 83)
        {
            preview_sequence = preview_sequence.wrapping_add(1);
            let annotated_preview;
            let preview_source = if burn_annotations && burn_pointer {
                &out
            } else {
                annotated_preview = {
                    let mut frame = out.clone();
                    if !burn_annotations {
                        overlay_annotations(&mut frame, source.0, source.1, crop, &annotations);
                    }
                    if !burn_pointer {
                        if sample.updated_ms > 0 {
                            let pos = cursor_output_pos(
                                src_w,
                                src_h,
                                crop,
                                kelios_focus::Vec2::new(sample.x, sample.y),
                            );
                            transform::overlay_cursor(
                                &mut frame,
                                source.0,
                                source.1,
                                pos.x,
                                pos.y,
                                scale,
                                sample.pixel_scale,
                                sample.kind,
                                cursor_size_percent,
                            );
                        }
                        for event in &ripples {
                            let position = cursor_output_pos(
                                src_w,
                                src_h,
                                crop,
                                kelios_focus::Vec2::new(event.x, event.y),
                            );
                            let progress = now.saturating_sub(event.pressed_ms) as f32
                                / transform::RIPPLE_DURATION_MS as f32;
                            transform::overlay_ripple(
                                &mut frame, source.0, source.1, position.x, position.y, progress,
                            );
                        }
                    }
                    frame
                };
                &annotated_preview
            };
            let frame = if cfg!(windows) {
                make_native_recording_preview(preview_source, source.0, source.1, preview_sequence)
            } else {
                make_recording_preview(preview_source, source.0, source.1, preview_sequence)
            };
            if let Some(frame) = frame {
                *preview.lock().unwrap_or_else(|value| value.into_inner()) = Some(frame);
                last_preview_ms = now;
            }
        }
        for slot in 0..emit_count {
            let data = if slot + 1 == emit_count {
                std::mem::take(&mut out)
            } else {
                out.clone()
            };
            if enc_tx.send(EncodedFrame { data }).is_err() {
                return Ok(());
            }
        }
        stats
            .frames_encoded
            .fetch_add(emit_count, Ordering::Relaxed);
        let duplicates = emit_count.saturating_sub(u64::from(fresh_since_emit));
        stats
            .frames_duplicated
            .fetch_add(duplicates, Ordering::Relaxed);
        frames_emitted = due;
        fresh_since_emit = false;
        if stop.load(Ordering::Relaxed) || source_disconnected {
            break;
        }
    }
    info!(
        "transform stopped: {} encoded ({} duplicated), {} dropped in transit",
        stats.frames_encoded.load(Ordering::Relaxed),
        stats.frames_duplicated.load(Ordering::Relaxed),
        stats.frames_dropped_transform.load(Ordering::Relaxed)
    );
    Ok(())
}

#[cfg(test)]
mod pacing_tests {
    use super::*;

    #[test]
    fn pause_and_lost_button_state_end_drag_without_resume_phantom_press() {
        use kelios_project::InteractionKind::{PointerDown, PointerUp};
        let mut buttons = RecordingDragButtons::default();
        assert_eq!(buttons.update(true, false), Some(PointerDown));
        assert_eq!(buttons.update(true, false), None);
        assert_eq!(buttons.update(true, true), Some(PointerUp));
        assert_eq!(buttons.update(true, false), None);
        assert_eq!(buttons.update(false, false), None);
        assert_eq!(buttons.update(true, false), Some(PointerDown));
        assert_eq!(buttons.update(false, false), Some(PointerUp));
    }

    #[test]
    fn frame_count_tracks_wall_clock_without_millisecond_rounding() {
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 24), 24);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 60), 60);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 144), 144);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 360), 360);
        assert_eq!(frame_count_for_duration(Duration::from_secs(1), 500), 500);
        assert_eq!(frame_count_for_duration(Duration::from_millis(500), 75), 37);
    }

    #[test]
    fn recording_preview_converts_bgra_to_rgba() {
        let frame = make_recording_preview(&[1, 2, 3, 255, 4, 5, 6, 128], 2, 1, 7).unwrap();
        assert_eq!((frame.width, frame.height, frame.sequence), (2, 1, 7));
        assert_eq!(&*frame.data, &[3, 2, 1, 255, 6, 5, 4, 128]);
    }

    #[test]
    fn recording_preview_rejects_malformed_frames() {
        assert!(make_recording_preview(&[0; 7], 2, 1, 1).is_none());
        assert!(make_recording_preview(&[], 0, 0, 1).is_none());
    }

    #[test]
    fn frame_durations_preserve_fractional_intervals() {
        assert_eq!(frame_duration(60, 60), Duration::from_secs(1));
        assert_eq!(frame_duration(144, 144), Duration::from_secs(1));
    }

    #[test]
    fn media_clock_excludes_paused_time() {
        let clock = MediaClock::new(Instant::now());
        clock.pause();
        let paused_at = clock.elapsed();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.elapsed(), paused_at);
        clock.resume();
        std::thread::sleep(Duration::from_millis(5));
        assert!(clock.elapsed() > paused_at);
    }

    #[test]
    fn armed_media_clock_does_not_include_pipeline_startup() {
        let clock = MediaClock::stopped();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(clock.elapsed(), Duration::ZERO);
        assert_eq!(frame_count_for_duration(clock.elapsed(), 75), 0);

        let epoch = clock.start();
        assert!(clock.is_started());
        assert!(Instant::now() >= epoch);
        std::thread::sleep(Duration::from_millis(15));
        assert!(frame_count_for_duration(clock.elapsed(), 75) >= 1);
    }
}
