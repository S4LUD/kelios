use super::*;

// Leave room for session-local control events within the manifest's 1M cap.
const MAX_INTERACTION_EVENTS: usize = 999_000;

pub(super) fn typing_interaction_position(
    sample: &CursorSample,
    source: (u32, u32),
) -> Option<(kelios_project::InteractionKind, (u16, u16))> {
    if let Some((x, y)) = sample.typing_focus.filter(|(x, y)| {
        x.is_finite()
            && y.is_finite()
            && *x >= 0.0
            && *y >= 0.0
            && *x < source.0 as f32
            && *y < source.1 as f32
    }) {
        return Some((
            kelios_project::InteractionKind::CaretActivity,
            normalized_interaction_position(x, y, source),
        ));
    }
    (sample.updated_ms > 0).then(|| {
        (
            kelios_project::InteractionKind::TypingActivity,
            normalized_interaction_position(sample.x, sample.y, source),
        )
    })
}

#[cfg(test)]
mod typing_tests {
    use super::*;
    #[test]
    fn native_caret_overrides_mouse_and_unavailable_geometry_falls_back_without_moving_pointer() {
        let mut sample = CursorSample {
            x: 100.0,
            y: 100.0,
            updated_ms: 10,
            typing_focus: Some((750.0, 500.0)),
            ..Default::default()
        };
        assert_eq!(
            typing_interaction_position(&sample, (1001, 1001)),
            Some((kelios_project::InteractionKind::CaretActivity, (7500, 5000)))
        );
        assert_eq!((sample.x, sample.y), (100.0, 100.0));
        for focus in [
            None,
            Some((f32::NAN, 0.0)),
            Some((-1.0, 0.0)),
            Some((1001.0, 0.0)),
        ] {
            sample.typing_focus = focus;
            assert_eq!(
                typing_interaction_position(&sample, (1001, 1001)),
                Some((
                    kelios_project::InteractionKind::TypingActivity,
                    (1000, 1000)
                ))
            );
        }
        sample.updated_ms = 0;
        assert_eq!(typing_interaction_position(&sample, (1001, 1001)), None);
        sample.typing_focus = Some((750.0, 500.0));
        assert!(typing_interaction_position(&sample, (1001, 1001)).is_some());
    }
}

#[derive(Default)]
pub(super) struct RecordingDragButtons {
    down: bool,
    await_release: bool,
}
impl RecordingDragButtons {
    pub(super) fn update(
        &mut self,
        held: bool,
        paused: bool,
    ) -> Option<kelios_project::InteractionKind> {
        if !held {
            self.await_release = false;
        }
        if paused {
            self.await_release = held;
        }
        let next = held && !paused && !self.await_release;
        if next == self.down {
            return None;
        }
        self.down = next;
        Some(if next {
            kelios_project::InteractionKind::PointerDown
        } else {
            kelios_project::InteractionKind::PointerUp
        })
    }
}

pub(super) fn normalized_interaction_position(x: f32, y: f32, source: (u32, u32)) -> (u16, u16) {
    let normalized = |value: f32, extent: u32| {
        if extent <= 1 || !value.is_finite() {
            return 0;
        }
        (value.clamp(0.0, extent.saturating_sub(1) as f32) * 10_000.0
            / extent.saturating_sub(1) as f32)
            .round() as u16
    };
    (normalized(x, source.0), normalized(y, source.1))
}

pub(super) fn push_interaction(
    interactions: &Arc<Mutex<Vec<kelios_project::InteractionEvent>>>,
    event: kelios_project::InteractionEvent,
) {
    let mut events = interactions
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if events.len() < MAX_INTERACTION_EVENTS {
        events.push(event);
    }
}

pub(super) fn recorded_cursor(
    kind: kelios_capture::CursorKind,
) -> kelios_project::CursorAppearance {
    match kind {
        kelios_capture::CursorKind::Arrow => kelios_project::CursorAppearance::Arrow,
        kelios_capture::CursorKind::Hand => kelios_project::CursorAppearance::Hand,
        kelios_capture::CursorKind::Grabbing => kelios_project::CursorAppearance::Grabbing,
        kelios_capture::CursorKind::Pencil => kelios_project::CursorAppearance::Pencil,
        kelios_capture::CursorKind::IBeam => kelios_project::CursorAppearance::IBeam,
        kelios_capture::CursorKind::Hidden => kelios_project::CursorAppearance::Hidden,
    }
}
