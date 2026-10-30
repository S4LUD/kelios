use super::*;

#[component]
pub(super) fn EditorVideoSlot(
    slot_id: String,
    video: Option<EditorPreviewVideo>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    active_video_slot: Signal<bool>,
    preview_aspect_ratio: Signal<f64>,
) -> Element {
    let mut playing = playing;
    let mut playhead_seconds = playhead_seconds;
    let active_video_slot = active_video_slot;
    let mut preview_aspect_ratio = preview_aspect_ratio;
    // Adjacent split clips often reuse the same src, so loadedmetadata does not
    // fire when an old slot is assigned the following clip. Prime that mapping
    // explicitly instead of discovering its stale source position at the cut.
    let mapping=video.as_ref().map(|video|(video.clip_id.clone(),video.source.clone(),
        video.source_start,video.timeline_start,video.duration,video.source_duration));
    let preparation_slot=slot_id.clone();
    use_effect(use_reactive!(|(mapping,preparation_slot)|{
        let Some(media)=editor_preview_slot_media(&preparation_slot) else { return; };
        let _=media.remove_attribute("data-handoff");
        let _=media.remove_attribute("data-handoff-key");
        let _=media.remove_attribute("data-handoff-catching-up");
        let Some((clip_id,source,source_start,_,duration,source_duration))=mapping else { return; };
        if media.get_attribute("data-clip-id").as_deref()!=Some(clip_id.as_str())
            || media.get_attribute("src").as_deref()!=Some(source.as_str())
            || media.get_attribute("data-editor-video-active").as_deref()!=Some("false") { return; }
        let _=media.pause();
        let _=media.set_attribute("class","editor-preview-media editor-preview-media-buffered");
        let _=media.set_attribute("data-ready","false");
        if media.ready_state()>=1 {
            media.set_playback_rate(source_duration/duration.max(0.000_001));
            if (media.current_time()-source_start).abs()>0.001 { media.set_current_time(source_start); }
            else if !media.seeking() && media.ready_state()>=2 { let _=media.set_attribute("data-ready","true"); }
        }
    }));
    let Some(video) = video else {
        return rsx! {
            video {
                id: "{slot_id}",
                class: "editor-preview-media editor-preview-media-buffered",
                preload: "auto",
                muted: true,
                "data-editor-video-active": "false",
                "data-ready": "false"
            }
        };
    };
    let metadata_slot = slot_id.clone();
    let canplay_slot = slot_id.clone();
    let seeked_slot = slot_id.clone();
    let update_slot = slot_id.clone();
    let play_slot = slot_id.clone();
    let pause_slot = slot_id.clone();
    let ended_slot = slot_id.clone();

    rsx! {
        video {
            id: "{slot_id}",
            class: if video.active { "editor-preview-media" } else { "editor-preview-media editor-preview-media-buffered" },
            src: "{video.source}",
            crossorigin: "anonymous",
            style: "{video.style}",
            preload: "auto",
            muted: true,
            "data-clip-id": "{video.clip_id}",
            "data-timeline-start": "{video.timeline_start}",
            "data-timeline-end": "{video.timeline_end}",
            "data-source-start": "{video.source_start}",
            "data-source-duration": "{video.source_duration}",
            "data-duration": "{video.duration}",
            "data-project-duration": "{video.project_duration}",
            "data-position-x-percent": "{video.position_x_percent}",
            "data-position-y-percent": "{video.position_y_percent}",
            "data-visual-scale": "{video.scale}",
            "data-editor-video-active": if video.active { "true" } else { "false" },
            "data-ready": if video.active { "true" } else { "false" },
            "data-has-next": if video.has_next { "true" } else { "false" },
            onloadedmetadata: move |_| {
                if let Some(media) = editor_preview_slot_media(&metadata_slot) {
                    let timeline_start = editor_media_number(&media, "data-timeline-start");
                    let timeline_end = editor_media_number(&media, "data-timeline-end");
                    let source_start = editor_media_number(&media, "data-source-start");
                    let active = media.get_attribute("data-editor-video-active").as_deref()
                        == Some("true");
                    let timeline = if active {
                        playhead_seconds().clamp(timeline_start, timeline_end)
                    } else {
                        timeline_start
                    };
                    let _ = media.set_attribute("data-ready", "false");
                    media.set_current_time(source_start + (timeline - timeline_start)
                        * video.source_duration / (timeline_end - timeline_start).max(0.000_001));
                    media.set_playback_rate(video.source_duration / (timeline_end - timeline_start).max(0.000_001));
                    if active {
                        if let Some(video) = media.dyn_ref::<web_sys::HtmlVideoElement>() {
                            let height = video.video_height();
                            if height > 0 {
                                preview_aspect_ratio
                                    .set(f64::from(video.video_width()) / f64::from(height));
                            }
                        }
                        sync_editor_preview_audio(timeline, playing()&&!editor_replay_pending(), !playing());
                        position_editor_camera_overlay();
                        if playing()&&!editor_replay_pending()&&!editor_timeline_holding() {
                            let _ = media.play();
                        }
                    }
                }
            },
            oncanplay: move |_| {
                if let Some(media) = editor_preview_slot_media(&canplay_slot) {
                    let _ = media.set_attribute("data-ready", "true");
                }
            },
            onseeked: move |_| {
                if let Some(media) = editor_preview_slot_media(&seeked_slot) {
                    if media.seeking()||media.ready_state()<2{return;}
                    let _ = media.set_attribute("data-ready", "true");
                    if media.get_attribute("data-editor-video-active").as_deref() == Some("true")
                        && playing()
                        && !editor_replay_pending()
                        && !editor_timeline_holding()
                        && media.paused()
                    {
                        let _ = media.play();
                    }
                }
            },
            ontimeupdate: move |_| {
                if editor_has_timeline_pauses(){return;}
                if let Some(media) = editor_preview_slot_media(&update_slot)
                    && media.get_attribute("data-editor-video-active").as_deref() == Some("true")
                    && playing()
                    && !editor_replay_pending()
                    && !media.has_attribute("data-handoff-catching-up")
                    && !editor_seek_pending()
                    && !media.seeking()
                    && media.ready_state() >= 2
                    && editor_preview_master_audio().is_none()
                {
                        let timeline = forward_playback_time(editor_media_timeline_seconds(&media),
                            editor_preview_live_timeline().unwrap_or_else(|| editor_media_timeline_seconds(&media)));
                        if let Some(next_timeline) = advance_editor_visual_boundary(
                            timeline,
                            active_video_slot,
                        ) {
                            playhead_seconds.set(next_timeline);
                            sync_editor_preview_audio(next_timeline, true, false);
                        } else {
                            playhead_seconds.set(timeline);
                            sync_editor_preview_audio(timeline, true, false);
                        }
                }
            },
            onplay: move |_| {
                if editor_seek_pending() { return; }
                if let Some(media) = editor_preview_slot_media(&play_slot)
                    && media.get_attribute("data-editor-video-active").as_deref() == Some("true")
                    && !editor_replay_pending()
                {
                        playing.set(true);
                        sync_editor_preview_audio(
                            editor_playback_timeline_seconds().or_else(editor_preview_live_timeline)
                                .unwrap_or_else(||editor_media_timeline_seconds(&media)),
                            true,
                            false,
                        );
                }
            },
            onpause: move |_| {
                if editor_seek_pending() { return; }
                if let Some(media) = editor_preview_slot_media(&pause_slot)
                    && media.get_attribute("data-editor-video-active").as_deref() == Some("true")
                    && !editor_replay_pending()
                {
                        sync_editor_preview_audio(
                            editor_playback_timeline_seconds().or_else(editor_preview_live_timeline)
                                .unwrap_or_else(||editor_media_timeline_seconds(&media)),
                            playing(),
                            false,
                        );
                }
            },
            onended: move |_| {
                if editor_has_timeline_pauses(){return;}
                if editor_replay_pending(){return;}
                if editor_seek_pending() { return; }
                if let Some(media) = editor_preview_slot_media(&ended_slot) {
                    if !media.ended(){return;}
                    if media.get_attribute("data-editor-video-active").as_deref() != Some("true") {
                        return;
                    }
                    let timeline_end = editor_media_number(&media, "data-timeline-end");
                    if media.get_attribute("data-has-next").as_deref() == Some("true") {
                        let timeline = editor_playback_timeline_seconds()
                            .or_else(editor_preview_live_timeline)
                            .unwrap_or(timeline_end)
                            .max(timeline_end);
                        if let Some(next_timeline) = advance_editor_visual_boundary(
                            timeline,
                            active_video_slot,
                        ) {
                            playhead_seconds.set(next_timeline);
                        }
                    } else if timeline_end < editor_media_number(&media,"data-project-duration") {
                        // Independent audio may continue beyond the last video.
                        let timeline = editor_playback_timeline_seconds().or_else(editor_preview_live_timeline).unwrap_or(timeline_end).max(timeline_end);
                        playhead_seconds.set(timeline);
                        sync_editor_audio_tail(timeline);
                        sync_editor_preview_audio(timeline, playing(), false);
                    } else {
                        playhead_seconds.set(timeline_end);
                        playing.set(false);
                        if let Some(camera) = editor_preview_camera() {
                            let _ = camera.set_attribute("data-playback-enabled", "false");
                            let _ = camera.pause();
                        }
                        sync_editor_preview_audio(timeline_end, false, false);
                    }
                }
            }
        }
    }
}
