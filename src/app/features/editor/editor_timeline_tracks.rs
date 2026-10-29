use super::editor_timeline_support::*;
use super::*;

#[path = "timeline_tracks/clip_drag.rs"]
mod clip_drag;
#[path = "timeline_tracks/clip_menu.rs"]
mod clip_menu;
#[path = "timeline_tracks/clip_view.rs"]
mod clip_view;
#[path = "timeline_tracks/transition_interval.rs"]
mod transition_interval;
#[path = "timeline_tracks/waveform.rs"]
mod waveform;

use clip_drag::move_clip_pointer;
use clip_menu::{ClipSpeedMenu, clip_speed_menu_position, render_clip_menu};
use clip_view::render_timeline_clip;

#[derive(Clone, Copy)]
struct ClipInteractionSignals {
    magnetic_snapping: Signal<bool>,
    on_select: EventHandler<String>,
    busy: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playhead_seconds: Signal<f64>,
    dragging_clip: Signal<Option<TimelineClipDrag>>,
    clip_speed_menu: Signal<Option<ClipSpeedMenu>>,
}

#[derive(Clone, Copy)]
struct TimelineScale {
    duration: u64,
    ticks_per_second: u32,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
}

#[component]
pub(super) fn TimelineTracks(
    magnetic_snapping: Signal<bool>,
    project: ProjectManifest,
    asset_paths: Vec<EditorAssetPath>,
    selected_clip: String,
    on_select: EventHandler<String>,
    busy: Signal<bool>,
    session: Signal<Option<EditorSessionInfo>>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
    playing: Signal<bool>,
    playhead_seconds: Signal<f64>,
    dragging_clip: Signal<Option<TimelineClipDrag>>,
    drag_snapshot: Option<TimelineClipDrag>,
    trim_edge: Option<u64>,
    drag_positions: std::collections::HashMap<String, u64>,
    duration: u64,
    ticks_per_second: u32,
    duration_seconds: f64,
    frame_rate_numerator: u32,
    frame_rate_denominator: u32,
) -> Element {
    let mute_busy = use_signal(|| false);
    let time_map=TimelineTimeMap::new(&project);
    let transition_actions = try_consume_context::<editor_transitions::TransitionActions>();
    let clip_speed_menu = use_signal(|| None::<ClipSpeedMenu>);
    let mut transition_samples = use_signal(|| None::<document::Eval>);
    use_effect(move || {
        if transition_samples.peek().is_none() {
            transition_samples.set(Some(document::eval(&format!(
                "const keliosTransitionGalleryRoot='#editor-timeline';\n{}\n{}",
                include_str!("../../../../assets/transition-effects.js"),
                include_str!("../../../../assets/transition-gallery.js"),
            ))));
        }
    });
    use_drop(move || {
        if let Some(current) = *transition_samples.peek() {
            let _ = current.send(serde_json::json!({"stop": true}));
        }
    });
    use_effect(move || {
        let Some(menu) = clip_speed_menu() else {
            return;
        };
        spawn(async move {
            next_animation_frame().await;
            if clip_speed_menu.peek().as_ref() != Some(&menu) {
                return;
            }
            let selector = if menu.show_speed {
                "#editor-video-clip-menu input"
            } else {
                "#editor-video-clip-menu [role='menuitem']"
            };
            if let Some(node) = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.query_selector(selector).ok().flatten())
                .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = node.focus();
            }
        });
    });
    let drag_project = std::rc::Rc::new(project.clone());
    let signals = ClipInteractionSignals {
        magnetic_snapping,
        on_select,
        busy,
        session,
        error,
        can_undo,
        can_redo,
        playhead_seconds,
        dragging_clip,
        clip_speed_menu,
    };
    let scale = TimelineScale {
        duration,
        ticks_per_second,
        duration_seconds,
        frame_rate_numerator,
        frame_rate_denominator,
    };
    let (visible_menu,menu_closing)=bubble_presence::use_bubble_presence(clip_speed_menu);
    rsx! {
        for track in project.tracks.iter().filter(|track| !matches!(
            track.kind,
            TrackKind::Camera | TrackKind::Annotations
        ) && !(matches!(track.kind,TrackKind::Stickers|TrackKind::Audio) && track.clips.is_empty())) {
            div { class: if matches!(track.kind,TrackKind::Microphone|TrackKind::SystemAudio) {"timeline-track-row timeline-recorded-audio-row"}else{"timeline-track-row"}, key: "{track.id}",
                if matches!(
                    track.kind,
                    TrackKind::Audio
                        | TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    button {
                        class: if track.muted {
                            "timeline-track-label timeline-track-mute muted"
                        } else {
                            "timeline-track-label timeline-track-mute"
                        },
                        title: if track.muted {
                            format!("Unmute {}", track.name)
                        } else {
                            format!("Mute {}", track.name)
                        },
                        aria_label: if track.muted {
                            format!("Unmute {}", track.name)
                        } else {
                            format!("Mute {}", track.name)
                        },
                        aria_pressed: track.muted,
                        disabled: busy() || mute_busy(),
                        onclick: {
                            let track_id = track.id.clone();
                            let muted = track.muted;
                            move |_| {
                                if !busy() {
                                    submit_editor_track_mute(
                                        track_id.clone(), !muted, EditorTrackMuteSignals {
                                            session, busy: mute_busy, error, can_undo, can_redo,
                                            playing, playhead_seconds,
                                        },
                                    );
                                }
                            }
                        },
                        {timeline_track_icon(track.kind, track.muted)}
                    }
                } else {
                    div {
                        class: "timeline-track-label",
                        title: "{track.name}",
                        aria_label: "{track.name}",
                        {timeline_track_icon(track.kind, false)}
                    }
                }
                div {
                    class: if drag_snapshot.as_ref().is_some_and(|drag| {
                        drag.original_track_id.is_some() && drag.target_track_id.as_deref() == Some(track.id.as_str())
                            && matches!(drag.kind, TimelineClipDragKind::Move)
                    }) {
                        if drag_snapshot.as_ref().is_some_and(|drag| drag.drop_valid) { "timeline-lane element-drop-valid" } else { "timeline-lane element-drop-invalid" }
                    } else { "timeline-lane" },
                    "data-layer-track": matches!(track.kind,TrackKind::Stickers|TrackKind::Audio).then(|| track.id.clone()),
                    "data-layer-kind": if track.kind==TrackKind::Audio {Some("audio")}else if track.kind==TrackKind::Stickers {Some("element")}else{None},
                    onclick: move |_| on_select.call(String::new()),
                    span {
                        class: "timeline-playhead-segment",
                        aria_hidden: "true"
                    }
                    if let Some(edge)=trim_edge {
                        span {class:"timeline-trim-guide",style:format!("left:{:.8}%;",time_map.percent(edge).clamp(0.0,100.0)),aria_hidden:"true"}
                    }
                    if let Some(target)=timeline_selection::snap_target() {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",time_map.percent(target)),aria_hidden:"true"}
                    }
                    if magnetic_snapping() && let Some(target)=drag_snapshot.as_ref().and_then(|drag|drag.snap_target) {
                        span {class:"timeline-snap-guide",style:format!("left:{:.8}%;",time_map.percent(target)),aria_hidden:"true"}
                    }
                    if let Some(drag) = drag_snapshot.as_ref().filter(|drag| {
                        drag.original_track_id.is_some() && drag.target_track_id.as_deref() == Some(track.id.as_str())
                            && drag.original_track_id != drag.target_track_id
                            && matches!(drag.kind, TimelineClipDragKind::Move)
                    }) {
                        span {
                            class: "timeline-element-drop-preview",
                            style: {let (start,len)=time_map.span(drag.proposed_start_ticks,drag.proposed_duration_ticks);format!("left: {:.5}%; width: {:.5}%;",start as f64*100.0/time_map.display_duration() as f64,len as f64*100.0/time_map.display_duration() as f64)},
                            aria_hidden: "true",
                            if drag.drop_valid { "Move here" } else { "Not enough space" }
                        }
                    }
                    for clip in track.clips.iter() {
                        {render_timeline_clip(&project,&time_map,track,clip,&asset_paths,&selected_clip,drag_snapshot.as_ref(),&drag_positions,&drag_project,signals,scale)}
                    }
                    if track.kind==TrackKind::Screen {
                        for cut in project.video_transition_cuts(&track.id).unwrap_or_default() {
                            {let effect=track.clips.iter().find(|clip|clip.id==cut.from_clip_id).and_then(|clip|clip.transition_out);
                            let applied=effect.is_some();
                            let label=effect.map_or_else(||"Add transition".to_string(),|effect|format!("Edit {} transition",effect.kind.label()));
                            rsx! {
                            button {r#type:"button",class:if applied {"timeline-transition-marker active"}else{"timeline-transition-marker"},title:format!("{} at {}",label,fmt_timeline_time(cut.at_ticks as f64/f64::from(ticks_per_second),true)),
                                aria_label:label,disabled:busy()||transition_actions.is_none(),
                                style:format!("left:{:.8}%;",time_map.percent(cut.at_ticks)),
                                onpointerdown:move |event|{event.stop_propagation();},
                                onclick:{let id=cut.from_clip_id.clone();move |event|{event.stop_propagation();if let Some(actions)=transition_actions{actions.open.call(id.clone());}}},
                                if let Some(effect)=effect {
                                    canvas {width:192,height:116,"data-transition-kind":effect.kind.key(),aria_hidden:"true"}
                                } else {
                                    Plus {size:12,stroke_width:2}
                                }
                            }}}
                        }
                    }
                }
                if track.kind == TrackKind::Screen {
                    button {
                        class: "timeline-add-button",
                        title: "Import and append media to the video track",
                        aria_label: "Import and append media to the video track",
                        disabled: busy(),
                        onclick: move |_| submit_editor_asset_import(
                            "video_track", session, busy, error, can_undo, can_redo,
                        ),
                        span { class: "timeline-add-icon",
                            Plus { size: 17, stroke_width: 2 }
                        }
                    }
                } else {
                    div { class: "timeline-add-spacer", aria_hidden: "true" }
                }
            }
            if track.clips.iter().any(|clip|project.narration_guides.contains_key(&clip.asset_id)) {
                div {class:"timeline-track-row timeline-recorded-audio-row timeline-story-guide-row",
                    div {class:"timeline-track-label",title:"Narration sentence guides",lucide_dioxus::TextQuote {size:15}}
                    div {class:"timeline-lane",aria_label:"Narration sentence guides",
                        for clip in &track.clips {
                            for (index,cue) in project.story_cues_for_clip(clip).into_iter().enumerate() {
                                button {r#type:"button",class:if playhead_seconds()>=cue.start_ticks as f64/f64::from(ticks_per_second.max(1)) && playhead_seconds()<cue.end_ticks as f64/f64::from(ticks_per_second.max(1)) {"timeline-clip timeline-story-cue active"}else{"timeline-clip timeline-story-cue"},
                                    key:"{clip.id}-cue-{index}",
                                    style:format!("left:{:.8}%;width:{:.8}%;",time_map.percent(cue.start_ticks),(time_map.percent(cue.end_ticks)-time_map.percent(cue.start_ticks)).max(0.0)),
                                    title:format!("{}–{} · {}",fmt_timeline_time(cue.start_ticks as f64/f64::from(ticks_per_second.max(1)),true),fmt_timeline_time(cue.end_ticks as f64/f64::from(ticks_per_second.max(1)),true),cue.text),
                                    aria_label:format!("Sentence {}: {}",index+1,cue.text),
                                    "data-cue-start":cue.start_ticks.to_string(),"data-cue-end":cue.end_ticks.to_string(),
                                    onpointerdown:move |event|event.stop_propagation(),
                                    onclick:move |event|{event.stop_propagation();playing.set(false);let seconds=cue.start_ticks as f64/f64::from(ticks_per_second.max(1));playhead_seconds.set(seconds);if let Some(media)=editor_preview_media(){let _=media.pause();}seek_editor_media_to_timeline(seconds,false);},
                                    span {"{index+1}. {cue.text}"}
                                }
                            }
                        }
                    }
                    div {class:"timeline-add-spacer"}
                }
            }
        }
        {render_clip_menu(&project,signals,visible_menu,menu_closing)}
    }
}

#[cfg(test)]
mod clip_speed_menu_tests {
    use super::*;
    #[test]
    fn context_menu_stays_in_viewport_and_prefers_above_the_click() {
        assert_eq!(clip_speed_menu_position(1800.0, 900.0, 1920.0, 1080.0), (1648.0, 680.0));
        assert_eq!(clip_speed_menu_position(20.0, 30.0, 500.0, 640.0), (20.0, 36.0));
    }
}
