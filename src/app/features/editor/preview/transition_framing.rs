use super::*;

/// Sample the same retained frames as the transition's media decoders, not the
/// empty inserted interval (which has no recording-owned zoom state).
pub(super) fn endpoint_zoom(
    project: &ProjectManifest,
    plan: Option<&kelios_project::AutoZoomPlan>,
    clip: &kelios_project::TimelineClip,
    incoming: bool,
) -> serde_json::Value {
    let frame_ticks = (u128::from(project.timebase.ticks_per_second)
        * u128::from(project.frame_rate.denominator)
        + u128::from(project.frame_rate.numerator.max(1)) / 2)
        / u128::from(project.frame_rate.numerator.max(1));
    let offset = if incoming {
        0
    } else {
        clip.duration_ticks
            .saturating_sub(frame_ticks.max(1) as u64)
    };
    let tick = clip.timeline_start_ticks.saturating_add(offset);
    let zoom = project
        .recording_source_time_at(tick)
        .and_then(|_| plan.map(|plan| plan.transform_at(tick)))
        .unwrap_or_default();
    serde_json::json!({"scale":zoom.scale,"focus_x":zoom.focus_x,"focus_y":zoom.focus_y})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_keep_their_own_zoom_and_imports_stay_unzoomed() {
        let mut project = ProjectManifest::new("transition-framing", 4.0, 30);
        project.add_recording_track(TrackKind::Screen, "source.mp4");
        project
            .apply_edit(EditOperation::Split {
                clip_id: "clip-screen".into(),
                timeline_ticks: 2_000_000,
            })
            .unwrap();
        project
            .apply_edit(EditOperation::SetTransition {
                clip_id: "clip-screen".into(),
                transition: Some(kelios_project::ClipTransition {
                    kind: kelios_project::TransitionKind::SwipeLeft,
                    duration_ticks: 1_000_000,
                    inserted: true,
                    speed_base_duration_ticks: None,
                }),
            })
            .unwrap();
        let plan = kelios_project::AutoZoomPlan {
            algorithm_version: kelios_project::AUTO_ZOOM_ALGORITHM_VERSION,
            settings: Default::default(),
            segments: vec![kelios_project::AutoZoomSegment {
                start_ticks: 0,
                enter_until_ticks: 100_000,
                hold_until_ticks: 2_000_000,
                end_ticks: 2_000_000,
                scale_milli: 2000,
                focus_glide_ticks: None,
                framing: vec![],
                focus: vec![kelios_project::AutoZoomFocusPoint {
                    at_ticks: 0,
                    x: 2500,
                    y: 7500,
                }],
            }],
        };
        let outgoing = &project.tracks[0].clips[0];
        let incoming = &project.tracks[0].clips[1];
        assert_eq!(
            endpoint_zoom(&project, Some(&plan), outgoing, false),
            serde_json::json!({"scale":2.0,"focus_x":0.25,"focus_y":0.75})
        );
        assert_eq!(
            endpoint_zoom(&project, Some(&plan), incoming, true)["scale"],
            1.0
        );
        assert_eq!(endpoint_zoom(&project, None, outgoing, false)["scale"], 1.0);
        project.recording_source_asset_id = Some("another-recording".into());
        assert_eq!(
            endpoint_zoom(&project, Some(&plan), &project.tracks[0].clips[0], false)["scale"],
            1.0
        );
    }
}
