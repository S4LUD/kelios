use super::*;
use std::rc::Rc;

#[derive(Clone)]
struct Geometry {
    pointer: i32,
    left: f64,
    width: f64,
    map: Rc<TimelineTimeMap>,
    fps: (u32, u32),
}
impl Geometry {
    fn target(&self, client_x: f64) -> Option<f64> {
        if !client_x.is_finite() || !self.width.is_finite() || self.width <= 0.0 {
            return None;
        }
        let fraction = ((client_x - self.left) / self.width).clamp(0.0, 1.0);
        let duration = self.map.duration as f64 / f64::from(self.map.ticks_per_second.max(1));
        Some(snap_timeline_seconds(
            self.map.seek_fraction(fraction) * duration,
            duration,
            self.fps.0,
            self.fps.1,
        ))
    }
}

/// Latest-target-wins queue. No signal reads subscribe the render tree to raw
/// pointer events; only a changed, frame-batched target updates the playhead.
#[derive(Default)]
struct Pending {
    target: Option<f64>,
    applied: Option<f64>,
    scheduled: bool,
    generation: u64,
}
impl Pending {
    fn schedule(&mut self) -> Option<u64> {
        if self.scheduled || self.target.is_none() {
            return None;
        }
        self.scheduled = true;
        Some(self.generation)
    }
    fn take(&mut self) -> Option<f64> {
        let target = self.target.take()?;
        if self.applied == Some(target) {
            return None;
        }
        self.applied = Some(target);
        Some(target)
    }
    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.scheduled = false;
        self.target = None;
    }
}

#[derive(Default)]
struct ScrubState {
    pending: Pending,
    geometry: Option<Geometry>,
    owner: Option<(String, Option<EditorRevisionInfo>)>,
    resume: bool,
}

#[derive(Clone, Copy)]
pub(super) struct TimelineScrub {
    state: Signal<ScrubState>,
    session: Signal<Option<EditorSessionInfo>>,
    playing: Signal<bool>,
    playhead: Signal<f64>,
    scrubbing: Signal<bool>,
}

pub(super) fn use_timeline_scrub(
    session: Signal<Option<EditorSessionInfo>>,
    playing: Signal<bool>,
    playhead: Signal<f64>,
    scrubbing: Signal<bool>,
) -> TimelineScrub {
    let state = use_signal(ScrubState::default);
    let controller = TimelineScrub {
        state,
        session,
        playing,
        playhead,
        scrubbing,
    };
    use_effect(move || {
        let owner = session
            .read()
            .as_ref()
            .map(|active| (active.output_path.clone(), active.edit_revision.clone()));
        if controller.state.peek().geometry.is_some() && controller.state.peek().owner != owner {
            controller.cancel();
        }
    });
    // Dioxus cancels scope-owned RAF tasks on unmount; also release capture and
    // invalidate pending generations before their signals are disposed.
    use_drop(move || controller.cancel());
    controller
}

impl TimelineScrub {
    fn current_owner(self) -> Option<(String, Option<EditorRevisionInfo>)> {
        self.session
            .peek()
            .as_ref()
            .map(|active| (active.output_path.clone(), active.edit_revision.clone()))
    }
    pub(super) fn begin(
        mut self,
        pointer: i32,
        client_x: f64,
        map: Rc<TimelineTimeMap>,
        fps: (u32, u32),
    ) {
        if !client_x.is_finite() || self.state.peek().geometry.is_some() {
            return;
        }
        let Some(ruler) = editor_timeline_ruler() else {
            return;
        };
        let rect = ruler.get_bounding_client_rect();
        if rect.width() <= 0.0 {
            return;
        }
        self.cancel();
        request_pause_seek();
        let resume = *self.playing.peek();
        if resume {
            toggle_editor_preview(self.playing, self.playhead);
        }
        let owner = self.current_owner();
        {
            let mut state = self.state.write();
            state.pending.applied = None;
            state.geometry = Some(Geometry {
                pointer,
                left: rect.left(),
                width: rect.width(),
                map,
                fps,
            });
            state.owner = owner;
            state.resume = resume;
        }
        self.scrubbing.set(true);
        let _ = ruler.set_pointer_capture(pointer);
        self.queue(pointer, client_x);
    }
    pub(super) fn queue(mut self, pointer: i32, client_x: f64) {
        let target = {
            let state = self.state.peek();
            state
                .geometry
                .as_ref()
                .filter(|g| g.pointer == pointer)
                .and_then(|g| g.target(client_x))
        };
        let Some(target) = target else {
            return;
        };
        self.state.write().pending.target = Some(target);
        self.schedule();
    }
    fn schedule(mut self) {
        let generation = self.state.write().pending.schedule();
        let Some(generation) = generation else {
            return;
        };
        spawn(async move {
            next_animation_frame().await;
            if self.state.peek().pending.generation != generation {
                return;
            }
            self.state.write().pending.scheduled = false;
            self.flush(false);
        });
    }
    fn flush(mut self, force: bool) {
        if self.state.peek().owner != self.current_owner() {
            self.cancel();
            return;
        }
        let Some(target) = self.state.peek().pending.target else {
            return;
        };
        let Some(geometry) = self.state.peek().geometry.clone() else {
            return;
        };
        let duration = geometry.map.duration as f64 / f64::from(geometry.map.ticks_per_second);
        sync_editor_playback_readouts(target, duration);
        // The requested clock owns captions and overlays. A busy video decoder
        // may defer its frame, but must not hold the rest of the preview back.
        if *self.playhead.peek() != target {
            self.playhead.set(target);
        }
        // Let an in-flight decoder seek finish before issuing another one.
        // Keep only the latest target; release always forces the exact final seek.
        let busy = editor_preview_media().is_some_and(|media| {
            media.seeking()
                && target >= editor_media_number(&media, "data-timeline-start")
                && target <= editor_media_number(&media, "data-timeline-end")
        });
        if busy && !force {
            // Schedule without another pointer event, so the last queued target
            // is not stranded when the pointer stops while the decoder is busy.
            self.schedule();
            return;
        }
        let Some(target) = self.state.write().pending.take() else {
            return;
        };
        seek_editor_media_to_timeline(target, false);
    }
    pub(super) fn finish(mut self, pointer: Option<i32>, client_x: Option<f64>) {
        let Some(geometry) = self.state.peek().geometry.clone() else {
            return;
        };
        if pointer.is_some_and(|pointer| pointer != geometry.pointer) {
            return;
        }
        if let Some(x) = client_x {
            self.queue(geometry.pointer, x);
        }
        self.flush(true);
        let (resume, generation, owner) = {
            let mut state = self.state.write();
            let resume = state.resume;
            state.pending.invalidate();
            state.geometry = None;
            state.resume = false;
            (resume, state.pending.generation, state.owner.clone())
        };
        self.scrubbing.set(false);
        if let Some(ruler) = editor_timeline_ruler() {
            let _ = ruler.release_pointer_capture(geometry.pointer);
        }
        if resume {
            spawn(async move {
                next_animation_frame().await;
                if self.state.peek().pending.generation != generation
                    || self.current_owner() != owner
                    || *self.playing.peek()
                {
                    return;
                }
                let target = *self.playhead.peek();
                if target >= geometry.map.duration as f64 / f64::from(geometry.map.ticks_per_second)
                {
                    return;
                }
                self.playing.set(true);
                seek_editor_media_to_timeline(target, true);
                if let Some(camera) = editor_preview_camera() {
                    let _ = camera.set_attribute("data-playback-enabled", "true");
                }
                if let Some(media) = editor_preview_media()
                    && !editor_timeline_holding()
                    && target >= editor_media_number(&media, "data-timeline-start")
                    && target < editor_media_number(&media, "data-timeline-end")
                {
                    let _ = media.play();
                }
            });
        }
    }
    fn cancel(mut self) {
        let pointer = {
            let mut state = self.state.write();
            let pointer = state.geometry.take().map(|g| g.pointer);
            state.pending.invalidate();
            state.resume = false;
            pointer
        };
        if *self.scrubbing.peek() {
            self.scrubbing.set(false);
        }
        if let (Some(pointer), Some(ruler)) = (pointer, editor_timeline_ruler()) {
            let _ = ruler.release_pointer_capture(pointer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_frame_is_scheduled_and_cancel_invalidates_its_generation() {
        let mut queue = Pending::default();
        assert_eq!(queue.schedule(), None);
        queue.target = Some(1.0);
        let generation = queue.schedule().unwrap();
        for tick in 2..500 {
            queue.target = Some(tick as f64);
            assert_eq!(queue.schedule(), None);
        }
        assert_eq!(queue.take(), Some(499.0));
        queue.invalidate();
        queue.target = Some(10.0);
        assert_ne!(queue.schedule(), Some(generation));
        assert_eq!(queue.take(), Some(10.0));
    }
    #[test]
    fn cached_geometry_clamps_and_snaps_without_reading_dom() {
        let project = ProjectManifest::new("scrub", 10.0, 30);
        let mut geometry = Geometry {
            pointer: 1,
            left: 100.0,
            width: 1000.0,
            map: Rc::new(TimelineTimeMap::new(&project)),
            fps: (30, 1),
        };
        assert_eq!(geometry.target(0.0), Some(0.0));
        assert_eq!(geometry.target(1200.0), Some(10.0));
        assert_eq!(geometry.target(600.0), Some(5.0));
        assert_eq!(geometry.target(f64::NAN), None);
        geometry.width = 0.0;
        assert_eq!(geometry.target(600.0), None);
    }
    #[test]
    fn pointer_bursts_keep_only_the_latest_and_release_is_exact() {
        let mut queue = Pending::default();
        for tick in 0..500 {
            queue.target = Some(tick as f64 / 30.0);
        }
        assert_eq!(queue.take(), Some(499.0 / 30.0));
        assert_eq!(queue.take(), None);
        queue.target = Some(499.0 / 30.0);
        assert_eq!(queue.take(), None);
        queue.target = Some(8.25);
        assert_eq!(queue.take(), Some(8.25));
        let old = queue.generation;
        queue.target = Some(9.0);
        queue.scheduled = true;
        queue.invalidate();
        assert_ne!(queue.generation, old);
        assert!(!queue.scheduled);
        assert_eq!(queue.take(), None);
    }
}
