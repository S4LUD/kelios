/// CSS/FFmpeg zoom focus is a transform origin, not a crop-center coordinate.
/// Convert the caret to that origin and keep a 20% inner margin on each axis.
/// Nearby character advances do not pan; a line wrap recenters only the axes
/// that leave the safe viewport. Existing motion easing supplies the glide.
pub(super) fn caret_focus(
    point: (u16, u16),
    previous: Option<(u16, u16)>,
    scale_milli: u16,
) -> (u16, u16) {
    let extent = 1000.0 / f64::from(scale_milli.max(1000));
    let axis = |caret: u16, previous: Option<u16>| {
        if extent >= 1.0 {
            return 5000;
        }
        let caret = f64::from(caret.min(10_000)) / 10_000.0;
        if let Some(focus) = previous {
            let left = f64::from(focus) / 10_000.0 * (1.0 - extent);
            if caret >= left + extent * 0.2 && caret <= left + extent * 0.8 {
                return focus;
            }
        }
        (((caret - extent * 0.5) / (1.0 - extent)).clamp(0.0, 1.0) * 10_000.0).round() as u16
    };
    (
        axis(point.0, previous.map(|p| p.0)),
        axis(point.1, previous.map(|p| p.1)),
    )
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn caret_metadata_generates_one_stable_smooth_zoom_across_long_lines_and_wraps() {
        let events = [
            (1_000_000, 5000, 5000),
            (1_400_000, 5200, 5000),
            (1_800_000, 7500, 5000),
            (2_200_000, 3000, 8000),
            (2_600_000, 3000, 8100),
        ]
        .map(|(at_ticks, x, y)| InteractionEvent {
            at_ticks,
            x,
            y,
            kind: InteractionKind::CaretActivity,
            cursor: CursorAppearance::IBeam,
        });
        let settings = AutoZoomSettings {
            intensity: AutoZoomIntensity::Close,
            ..Default::default()
        };
        let plan = AutoZoomPlan::generate(settings, &events, 5_000_000).unwrap();
        assert_eq!(plan.segments.len(), 1);
        let points = &plan.segments[0].focus;
        assert_eq!(
            points
                .iter()
                .map(|point| (point.x, point.y))
                .collect::<Vec<_>>(),
            vec![(5000, 5000), (10000, 5000), (1000, 10000)]
        );
        for point in &points[1..] {
            let before = plan.transform_at(point.at_ticks.saturating_sub(1));
            let after = plan.transform_at(point.at_ticks + 1);
            assert!((before.focus_x - after.focus_x).abs() < 0.0001);
            assert!((before.focus_y - after.focus_y).abs() < 0.0001);
        }
        let frame = plan.transform_at(2_800_000);
        assert!((frame.focus_x - 0.1).abs() < 0.0001);
        assert!((frame.focus_y - 1.0).abs() < 0.0001);
        let mut project = ProjectManifest::new("caret-roundtrip", 5.0, 30);
        project.interactions = events.to_vec();
        project.auto_zoom = Some(plan.clone());
        let decoded = crate::decode_manifest(
            &crate::encode_manifest(&project).unwrap(),
            "caret-roundtrip",
        )
        .unwrap();
        assert_eq!(decoded.interactions, events);
        assert_eq!(decoded.auto_zoom.as_ref(), Some(&plan));
        let encoded = serde_json::to_value(&events[0]).unwrap();
        assert_eq!(encoded["kind"], "caret_activity");
        assert_eq!(
            encoded.as_object().unwrap().len(),
            5,
            "Only geometry/time/type/cursor, no text"
        );
        let roundtrip: InteractionEvent = serde_json::from_value(encoded).unwrap();
        assert_eq!(roundtrip, events[0]);
        project.add_recording_track(TrackKind::Screen, "screen.mp4");
        project
            .apply_edit(EditOperation::SetTrackSpeed {
                track_id: "track-screen".into(),
                speed_milli: 2000,
            })
            .unwrap();
        let faster = project.timeline_auto_zoom().unwrap();
        for at in [1_200_000, 1_900_000, 2_300_000, 2_800_000] {
            let normal = plan.transform_at(at);
            let retimed = faster.transform_at(at / 2);
            assert!((normal.scale - retimed.scale).abs() < 0.0001);
            assert!((normal.focus_x - retimed.focus_x).abs() < 0.0001);
            assert!((normal.focus_y - retimed.focus_y).abs() < 0.0001);
        }
        assert_eq!(
            project.interactions, events,
            "Speed edits never rewrite source caret metadata"
        );
    }
    #[test]
    fn character_advances_stay_stable_but_long_lines_and_wraps_reframe() {
        assert_eq!(caret_focus((5000, 5000), None, 2000), (5000, 5000));
        assert_eq!(
            caret_focus((6000, 5100), Some((5000, 5000)), 2000),
            (5000, 5000)
        );
        assert_eq!(
            caret_focus((7500, 5100), Some((5000, 5000)), 2000),
            (10000, 5000)
        );
        assert_eq!(
            caret_focus((3000, 8000), Some((10000, 5000)), 2000),
            (1000, 10000)
        );
        assert_eq!(caret_focus((0, 10000), None, 1000), (5000, 5000));
    }
    #[test]
    fn centering_uses_the_actual_zoom_origin_math_at_every_intensity() {
        for scale in [1350, 1650, 2000] {
            let focus = caret_focus((5500, 4500), None, scale);
            let extent = 1000.0 / f64::from(scale);
            for (point, origin) in [(5500, focus.0), (4500, focus.1)] {
                let visible = (f64::from(point) / 10000.0
                    - f64::from(origin) / 10000.0 * (1.0 - extent))
                    / extent;
                assert!((visible - 0.5).abs() < 0.0001);
            }
        }
    }
}
