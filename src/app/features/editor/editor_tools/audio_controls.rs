use super::*;

#[component]
pub(crate) fn AudioClipControls(
    clip: TimelineClip,
    session: Signal<Option<EditorSessionInfo>>,
    busy: Signal<bool>,
    error: Signal<String>,
    can_undo: Signal<bool>,
    can_redo: Signal<bool>,
) -> Element {
    let clip_id = clip.id.clone();
    let controls_saving = busy() || editor_commands::editor_edits_pending();
    let trim_id = clip.id.clone();
    let can_trim = session.read().as_ref().is_some_and(|active| {
        active
            .project
            .audio_duration_trimmed_to_video(&clip.id)
            .is_ok_and(|duration| duration < clip.duration_ticks)
    });
    let gain = clip.audio.gain_milli;
    let fade_in_ms = clip.audio.fade_in_ticks / 1_000;
    let fade_out_ms = clip.audio.fade_out_ticks / 1_000;
    let duration_ms = clip.duration_ticks / 1_000;
    let fade_in_clip_id = clip.id.clone();
    let fade_out_clip_id = clip.id.clone();
    let mute_id = clip.id.clone();
    let muted = clip.audio.muted;
    rsx! { section { class: "editor-audio-controls",
        label {class:"audio-clip-mute-row",
            span {"Mute clip"}
            input {r#type:"checkbox",checked:muted,disabled:busy(),
                onchange:move |event|submit_editor_edit(EditOperation::SetAudio{clip_id:mute_id.clone(),gain_milli:gain,muted:event.checked()},session,busy,error,can_undo,can_redo),
            }
        }
            SettingsValueSlider {label:"Volume", aria_label: "Selected audio volume", min: 0.0, max: 2000.0, step: 10.0, value: f64::from(gain), disabled: controls_saving,format:SliderValueFormat::PercentMilli,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::SetAudio {
                    clip_id: clip_id.clone(), gain_milli: value.round() as u16, muted,
                }, session, busy, error, can_undo, can_redo),
            }
            SettingsValueSlider {label:"Fade in", aria_label: "Fade in", min: 0.0, max: duration_ms.saturating_sub(fade_out_ms) as f64, step: 100.0, value: fade_in_ms as f64, disabled: controls_saving,format:SliderValueFormat::SecondsMillis,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                    clip_id: fade_in_clip_id.clone(), fade_in_ticks: Some(value.round() as u64 * 1_000), fade_out_ticks: None,
                }, session, busy, error, can_undo, can_redo),
            }
            SettingsValueSlider {label:"Fade out", aria_label: "Fade out", min: 0.0, max: duration_ms.saturating_sub(fade_in_ms) as f64, step: 100.0, value: fade_out_ms as f64, disabled: controls_saving,format:SliderValueFormat::SecondsMillis,
                oncommit: move |value: f64| submit_editor_edit(EditOperation::PatchAudioFades {
                    clip_id: fade_out_clip_id.clone(), fade_in_ticks: None, fade_out_ticks: Some(value.round() as u64 * 1_000),
                }, session, busy, error, can_undo, can_redo),
            }
        div {class:"audio-clip-trim-action",
            button { disabled:busy() || !can_trim,
                title:if can_trim {"Shorten this audio clip to the main video's end"}else{"Available when this audio clip crosses the main video's end"},
                onclick:move |_|submit_editor_edit(EditOperation::TrimAudioToVideoEnd {clip_id:trim_id.clone()},session,busy,error,can_undo,can_redo),
                Scissors {size:15,stroke_width:2}
                "Trim to video end"
            }
            p {class:"editor-panel-hint","Your source audio stays unchanged."}
        }
    } }
}
