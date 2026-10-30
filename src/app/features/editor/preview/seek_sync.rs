use super::*;

type PreviewSource = (String, String, f64, f64, f64, f64);

#[derive(Default)]
struct PreviewSeekGate {
    previous: Option<(f64, PreviewSource)>,
}

impl PreviewSeekGate {
    fn changed(&mut self, timeline: f64, source: &PreviewSource) -> bool {
        let request = (timeline, source.clone());
        self.previous.replace(request.clone()).as_ref() != Some(&request)
    }
}

fn should_seek_source(requested: bool, playing: bool, pending: bool, seeking: bool, drift: f64) -> bool {
    requested && !seeking && (!playing || pending) && drift.abs() > 0.08
}

/// Synchronizes source seeks and recording overlays without changing media ownership.
pub(super) fn use_preview_seek(
    project: &ProjectManifest,
    asset_paths: &[EditorAssetPath],
    preview_clip: Option<&kelios_project::TimelineClip>,
    timeline_ticks: u64,
    session: Signal<Option<EditorSessionInfo>>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    timeline_metadata: TimelineMetadata,
) {
    let ticks_per_second = f64::from(project.timebase.ticks_per_second.max(1));
    let preview_seek = preview_clip.and_then(|clip| {
        let asset = project
            .assets
            .iter()
            .find(|asset| asset.id == clip.asset_id)?;
        let path = asset_paths
            .iter()
            .find(|location| location.asset_id == asset.id)
            .map(|location| location.path.as_str())?;
        Some((
            clip.id.clone(),
            editor_asset_source(path),
            clip.timeline_start_ticks as f64 / ticks_per_second,
            clip.timeline_start_ticks
                .saturating_add(clip.duration_ticks) as f64
                / ticks_per_second,
            clip.source_start_ticks as f64 / ticks_per_second,
            clip.source_duration_ticks() as f64 / ticks_per_second,
        ))
    });
    let effect_pointer_overlay = project.pointer_overlay;
    let effect_baked_cursor = project.baked_cursor;
    let effect_cursor_size_percent = project.cursor_size_percent;
    let effect_ticks_per_second = project.timebase.ticks_per_second;
    let effect_recording_active = project.recording_source_time_at(timeline_ticks).is_some();
    let background_only = preview_clip.is_none();
    let seek_gate =
        use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(PreviewSeekGate::default())));
    use_effect(move || {
        let timeline = playhead_seconds();
        let _project = session.read();
        if background_only && !playing() {
            spawn(async move {
                next_animation_frame().await;
                if playing() || playhead_seconds() != timeline {
                    return;
                }
                if let Some(active) = session.peek().as_ref() {
                    apply_editor_caption_overlay(&active.project, timeline);
                }
                seek_editor_media_to_timeline(timeline, false);
            });
        }
    });
    use_effect(move || {
        let timeline = playhead_seconds();
        let Some(
            source_mapping @ (
                clip_id,
                source,
                timeline_start,
                timeline_end,
                source_start,
                source_duration,
            ),
        ) = preview_seek.as_ref()
        else {
            return;
        };
        let Some(media) = editor_preview_media() else {
            return;
        };
        if media.get_attribute("data-clip-id").as_deref() != Some(clip_id.as_str())
            || media.get_attribute("src").as_deref() != Some(source.as_str())
        {
            return;
        }
        let desired_source = *source_start
            + (timeline.clamp(*timeline_start, *timeline_end) - *timeline_start) * *source_duration
                / (*timeline_end - *timeline_start).max(0.000_001);
        // Session/mixer/overlay updates may rerun this effect while the seek
        // signal still holds an old position. Only a changed seek or source
        // mapping may reposition the decoder; playback owns all other drift.
        let requested = seek_gate.borrow_mut().changed(timeline, source_mapping);
        // RAF may advance the requested position while a user seek catches up.
        // Do not restart that in-flight decode on every reactive frame.
        // A normal slot handoff changes this mapping too. Its decoded frame is
        // already prepared: do not re-seek it during the transition. Continuous
        // playback drift belongs to video_sync, not this reactive seek effect.
        if should_seek_source(requested, playing(), editor_seek_pending(), media.seeking(),
            media.current_time() - desired_source) {
            media.set_current_time(desired_source.max(0.0));
        }
        if playing()
            && !editor_timeline_holding()
            && !editor_replay_pending()
            && timeline < *timeline_end
            && media.paused()
            && !media.ended()
        {
            let _ = media.play();
        }
        let timeline = if playing() {
            editor_playback_timeline_seconds().unwrap_or(timeline)
        } else {
            timeline
        };
        let mapped = timeline_metadata.read();
        let mapped_interactions = mapped
            .as_ref()
            .map(|value| value.0.as_slice())
            .unwrap_or(&[]);
        let mapped_plan = mapped.as_ref().and_then(|value| value.1.as_ref());
        apply_editor_auto_zoom(
            effect_recording_active.then_some(mapped_plan).flatten(),
            effect_ticks_per_second,
            timeline,
        );
        apply_editor_pointer_overlay(
            effect_recording_active && effect_pointer_overlay,
            effect_baked_cursor,
            effect_cursor_size_percent,
            mapped_interactions,
            mapped_plan,
            effect_ticks_per_second,
            timeline,
        );
        if let Some(project) = session.read().as_ref().map(|active| &active.project) {
            apply_editor_caption_overlay(project, timeline);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_handoff_never_reseeks_the_prepared_slot() {
        for drift in [0.0, 0.09, 0.15, 0.3, -0.15] {
            assert!(!should_seek_source(true, true, false, false, drift));
        }
    }

    #[test]
    fn explicit_and_paused_seeks_still_work_without_restarting_pending_decode() {
        assert!(should_seek_source(true, true, true, false, 0.15));
        assert!(should_seek_source(true, false, false, false, 0.15));
        assert!(!should_seek_source(true, true, true, true, 0.15));
        assert!(!should_seek_source(true, false, true, true, 0.15));
        assert!(!should_seek_source(false, false, true, false, 0.15));
        assert!(!should_seek_source(true, false, true, false, 0.01));
    }

    fn source() -> PreviewSource {
        ("clip".into(), "video.mp4".into(), 0.0, 10.0, 2.0, 10.0)
    }

    #[test]
    fn mix_and_overlay_rerenders_do_not_reissue_the_last_seek() {
        let mut gate = PreviewSeekGate::default();
        assert!(gate.changed(2.0, &source()));
        for _ in 0..100 {
            assert!(!gate.changed(2.0, &source()));
        }
        assert!(
            gate.changed(5.0, &source()),
            "An explicit seek still repositions playback"
        );
        assert!(!gate.changed(5.0, &source()));
    }

    #[test]
    fn changed_source_and_retime_still_seek_at_the_same_playhead() {
        let mut gate = PreviewSeekGate::default();
        let mut mapping = source();
        assert!(gate.changed(2.0, &mapping));
        mapping.4 = 4.0;
        assert!(gate.changed(2.0, &mapping), "Source trim changed");
        mapping.5 = 5.0;
        assert!(gate.changed(2.0, &mapping), "Playback rate changed");
        mapping.1 = "replacement.mp4".into();
        assert!(gate.changed(2.0, &mapping));
        mapping.0 = "next-clip".into();
        assert!(gate.changed(2.0, &mapping));
    }
}
