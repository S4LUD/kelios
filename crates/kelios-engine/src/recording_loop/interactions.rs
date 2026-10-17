use super::*;

const MAX_INTERACTION_EVENTS: usize = 1_000_000;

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
