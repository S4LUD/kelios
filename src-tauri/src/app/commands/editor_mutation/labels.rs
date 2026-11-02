use super::*;

pub(super) fn editor_edit_label(operation: &EditOperation) -> String {
    match operation {
        EditOperation::SetTimelinePause { .. } => "Changed timeline pause".into(),
        EditOperation::RemoveTimelinePause { .. } => "Removed timeline pause".into(),
        EditOperation::LinkClips { .. } => "Linked clips".into(),
        EditOperation::UnlinkClips { .. } => "Unlinked clips".into(),
        EditOperation::DeleteSelection { .. } => "Deleted selected clips".into(),
        EditOperation::TransformSelection { .. } => String::from("Changed selected clips"),
        EditOperation::SetZoomOverride { .. } => String::from("Changed source zoom"),
        EditOperation::RemoveZoomOverride { .. } => String::from("Restored automatic zoom"),
        EditOperation::PatchCameraLayout { .. } => String::from("Changed camera segment layout"),
        EditOperation::SetDrawingDocument { .. } => String::from("Changed drawings"),
        EditOperation::ResetDrawingDocument { .. } => String::from("Restored original drawings"),
        EditOperation::TrimStart { .. } => String::from("Trimmed clip start"),
        EditOperation::TrimEnd { .. } => String::from("Trimmed clip end"),
        EditOperation::FitMediaToCaptions { .. } => String::from("Fit media to captions"),
        EditOperation::Split { .. } => String::from("Split clip"),
        EditOperation::Move { .. } => String::from("Moved clip"),
        EditOperation::MoveElementToTrack { .. } => String::from("Moved element between tracks"),
        EditOperation::DuplicateElement { .. } => String::from("Duplicated element"),
        EditOperation::DuplicateAudio { .. } => String::from("Duplicated audio clip"),
        EditOperation::DuplicateVideo { .. } => String::from("Duplicated video clip"),
        EditOperation::MoveAudioToTrack { .. } => String::from("Moved audio clip"),
        EditOperation::TrimAudioToVideoEnd { .. } => String::from("Trimmed audio to video end"),
        EditOperation::DeleteClip { .. } => String::from("Deleted clip"),
        EditOperation::DeleteRange { .. } => String::from("Removed timeline range"),
        EditOperation::StitchTrack { .. } => String::from("Closed track gaps"),
        EditOperation::SetCrop { .. } => String::from("Changed clip crop"),
        EditOperation::SetVisual { .. } => String::from("Changed clip appearance"),
        EditOperation::SetAudio { muted, .. } => {
            if *muted {
                String::from("Muted clip audio")
            } else {
                String::from("Changed clip audio")
            }
        }
        EditOperation::SetAudioFades { .. } | EditOperation::PatchAudioFades { .. } => {
            String::from("Changed audio fades")
        }
        EditOperation::AddAssetToTimeline { .. } => String::from("Added media to timeline"),
        EditOperation::AppendAssetToVideoTrack { .. } => String::from("Added media to video track"),
        EditOperation::SetElementVisual { .. } | EditOperation::PatchElementVisual { .. } => {
            String::from("Changed element appearance")
        }
        EditOperation::SetTransitions { scope, transition } => {
            match (scope, transition.is_some()) {
                (kelios_project::TransitionEditScope::AllCuts { .. }, true) => {
                    String::from("Changed transitions at all cuts")
                }
                (kelios_project::TransitionEditScope::AllCuts { .. }, false) => {
                    String::from("Removed transitions at all cuts")
                }
                (_, true) => String::from("Changed cut transition"),
                (_, false) => String::from("Removed cut transition"),
            }
        }
        EditOperation::SetTransition { transition, .. } => {
            if transition.is_some() {
                String::from("Changed clip transition")
            } else {
                String::from("Removed clip transition")
            }
        }
        EditOperation::SetTrackMuted { muted, .. } => {
            if *muted {
                String::from("Muted track")
            } else {
                String::from("Unmuted track")
            }
        }
        EditOperation::SetTranscriptSegmentText { .. } => String::from("Corrected transcript"),
        EditOperation::SetTranscriptWordText { .. } => String::from("Corrected transcript word"),
        EditOperation::SetCaptionsEnabled { enabled } => {
            if *enabled {
                String::from("Showed captions in video")
            } else {
                String::from("Hid captions from video")
            }
        }
        EditOperation::SetCaptionStyle { .. } => String::from("Changed caption style"),
        EditOperation::SetCaptionHighlight { .. } => String::from("Changed caption word highlight"),
        EditOperation::AddCaption { .. } => String::from("Added caption"),
        EditOperation::RemoveCaption { .. } => String::from("Removed caption"),
        EditOperation::SetCaptionTiming { .. } => String::from("Changed caption timing"),
        EditOperation::UpdateCaption { .. } => String::from("Changed caption"),
        EditOperation::SetVideoAdjustment { property, .. } => format!("Changed video {property:?}"),
        EditOperation::ResetVideoAdjustments => String::from("Reset video adjustments"),
        EditOperation::SetScopedVideoAdjustment {
            scope, property, ..
        } => format!(
            "Changed {} {property:?}",
            if matches!(scope, kelios_project::VideoFilterScope::Clip { .. }) {
                "clip"
            } else {
                "video track"
            }
        ),
        EditOperation::SetScopedVideoAdjustments { scope, .. } => format!(
            "Changed {} look",
            if matches!(scope, kelios_project::VideoFilterScope::Clip { .. }) {
                "clip"
            } else {
                "video track"
            }
        ),
        EditOperation::ResetScopedVideoAdjustments { scope } => format!(
            "Reset {} adjustments",
            if matches!(scope, kelios_project::VideoFilterScope::Clip { .. }) {
                "clip"
            } else {
                "video track"
            }
        ),
        EditOperation::SetOutputCanvas { .. }
        | EditOperation::SetReelsLayout { .. }
        | EditOperation::PatchOutputCanvas { .. }
        | EditOperation::SetCanvasPattern { .. }
        | EditOperation::SetCanvasFraming { .. }
        | EditOperation::SetCanvasFollow { .. }
        | EditOperation::SetCanvasAmbient { .. } => String::from("Changed output canvas"),
        EditOperation::SetClipSpeed { speed_milli, .. } => {
            format!(
                "Changed clip speed to {:.2}×",
                f64::from(*speed_milli) / 1_000.0
            )
        }
        EditOperation::SetTrackSpeed { speed_milli, .. } => {
            format!(
                "Changed video track speed to {:.2}×",
                f64::from(*speed_milli) / 1_000.0
            )
        }
        EditOperation::DeleteTranscriptWords { word_ids, .. } => {
            if word_ids.len() == 1 {
                String::from("Removed transcript word and media")
            } else {
                String::from("Removed transcript sentence and media")
            }
        }
    }
}
