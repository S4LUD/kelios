use super::*;

#[path = "commands/history.rs"]
mod history;
#[path = "commands/media_imports.rs"]
mod media_imports;
#[path = "commands/mutation_queue.rs"]
mod mutation_queue;
#[path = "commands/playback_edits.rs"]
mod playback_edits;

pub(super) use mutation_queue::{
    editor_edits_pending, editor_idle_revision, flush_editor_edits, submit_editor_drag_edit,
    use_editor_mutation_queue, wait_for_editor_edits,
    rebind_renamed_project,
};
// Preserve the named guard path even when callers infer its return type.
pub(super) use history::{
    EditorHistoryRestoreSignals, refresh_editor_history_state, submit_editor_history_action,
    submit_editor_history_restore,
};
pub(super) use media_imports::{
    create_blank_project, delete_editor_recording_path, load_editor_recording, submit_editor_asset_import,
    submit_editor_element_create, submit_editor_transcript_import,
};
#[allow(unused_imports)]
pub(super) use mutation_queue::EditorTransactionGuard;
pub(super) use playback_edits::{
    EditorTrackMuteSignals, submit_editor_track_mute, submit_editor_track_speed_edit,
};

use mutation_queue::queue_editor_edit;
use playback_edits::playhead_after_timeline_change;

#[cfg(test)]
fn editor_rename_needed(name: &str, current_name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name != current_name
}

pub(super) fn submit_editor_edit(
    operation: EditOperation,
    mut session: Signal<Option<EditorSessionInfo>>,
    mut busy: Signal<bool>,
    mut error: Signal<String>,
    mut can_undo: Signal<bool>,
    mut can_redo: Signal<bool>,
) {
    if queue_editor_edit(operation.clone(), session) {
        error.set(String::new());
        return;
    }
    if busy() {
        return;
    }
    busy.set(true);
    error.set(String::new());
    let expected_output_path = session
        .read()
        .as_ref()
        .map(|active| active.output_path.clone());
    let expected_session_id = session
        .read()
        .as_ref()
        .and_then(EditorSessionInfo::native_session_id);
    spawn(async move {
        let _transaction = wait_for_editor_edits().await;
        let args = serde_wasm_bindgen::to_value(&EditorEditArgs {
            operation,
            expected_output_path,
            expected_session_id,
        })
        .unwrap();
        match serde_wasm_bindgen::from_value::<EditorEditResp>(
            invoke("apply_editor_edit", args).await,
        ) {
            Ok(EditorEditResp {
                ok: true,
                data: Some(result),
                ..
            }) => {
                if let Some(active) = session.write().as_mut() {
                    active.project = result.project;
                }
                can_undo.set(result.can_undo);
                can_redo.set(result.can_redo);
            }
            Ok(response) => error.set(
                response
                    .error
                    .unwrap_or_else(|| String::from("Could not apply the edit.")),
            ),
            Err(_) => error.set(String::from("Unexpected editor response.")),
        }
        refresh_editor_history_state(can_undo, can_redo).await;
        busy.set(false);
    });
}

#[cfg(test)]
mod speed_playhead_tests {
    use super::*;

    #[test]
    fn track_speed_preserves_progress_inside_a_transition() {
        let mut original=ProjectManifest::new("transition-playhead",4.0,30);
        original.add_recording_track(TrackKind::Screen,"source.mp4");
        original.apply_edit(EditOperation::Split {clip_id:"clip-screen".into(),timeline_ticks:2_000_000}).unwrap();
        original.apply_edit(EditOperation::SetTransition {clip_id:"clip-screen".into(),transition:Some(kelios_project::ClipTransition {
            kind:kelios_project::TransitionKind::Fade,duration_ticks:1_000_000,inserted:true,speed_base_duration_ticks:None,
        })}).unwrap();
        let mut faster=original.clone();
        faster.apply_edit(EditOperation::SetTrackSpeed {track_id:"track-screen".into(),speed_milli:2000}).unwrap();
        assert_eq!(playhead_after_timeline_change(&original,&faster,2.5),1.25);
        assert_eq!(playhead_after_timeline_change(&faster,&original,1.25),2.5);
        assert_eq!(playhead_after_timeline_change(&original,&faster,3.5),1.75);
    }

    #[test]
    fn cuts_keep_playhead_on_surviving_source_or_clamp_to_new_end() {
        let mut original = ProjectManifest::new("cut-playhead", 4.0, 30);
        original.add_recording_track(TrackKind::Screen, "source.mp4");
        original.apply_edit(EditOperation::Split { clip_id: "clip-screen".into(), timeline_ticks: 2_000_000 }).unwrap();
        let mut edited = original.clone();
        edited.apply_edit(EditOperation::DeleteClip { clip_id: "clip-screen".into() }).unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &edited, 3.0), 1.0);
        assert_eq!(playhead_after_timeline_change(&original, &edited, 4.0), 2.0);
        let mut trimmed = original.clone();
        let clip_id = trimmed.tracks[0].clips[1].id.clone();
        trimmed.apply_edit(EditOperation::TrimStart { clip_id, delta_ticks: 500_000 }).unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &trimmed, 3.0), 3.0);
    }

    #[test]
    fn focus_blur_empty_or_unchanged_names_never_request_a_rename() {
        for draft in ["", "   ", "kelios-recording", "  kelios-recording  "] {
            assert!(!editor_rename_needed(draft, "kelios-recording"));
        }
        assert!(editor_rename_needed("My demo", "kelios-recording"));
    }

    #[test]
    fn speed_change_keeps_the_same_source_frame_across_split_clips() {
        let mut original = ProjectManifest::new("speed-playhead", 4.0, 30);
        original.add_recording_track(TrackKind::Screen, "source.mp4");
        original
            .apply_edit(EditOperation::Split {
                clip_id: String::from("clip-screen"),
                timeline_ticks: 2_000_000,
            })
            .unwrap();
        let track_id = original.tracks[0].id.clone();
        let mut faster = original.clone();
        faster
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: track_id.clone(),
                speed_milli: 2_000,
            })
            .unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &faster, 1.5), 0.75);
        assert_eq!(playhead_after_timeline_change(&original, &faster, 3.0), 1.5);
        let mut slower = original.clone();
        slower
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id,
                speed_milli: 500,
            })
            .unwrap();
        assert_eq!(playhead_after_timeline_change(&original, &slower, 3.0), 6.0);
    }
}
