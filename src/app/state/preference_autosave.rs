//! One pending snapshot and one in-flight save; no obsolete slider backlog.
pub(super) struct AutosaveQueue<T> {
    pub(super) saved: T,
    observed: T,
    pending: Option<T>,
    quiet_ticks: u8,
    failures: u8,
}

impl<T: Clone + PartialEq> AutosaveQueue<T> {
    pub(super) fn new(saved: T) -> Self {
        Self { observed: saved.clone(), saved, pending: None, quiet_ticks: 0, failures: 0 }
    }

    pub(super) fn observe(&mut self, value: T) {
        if value != self.observed {
            self.observed = value.clone();
            self.pending = (value != self.saved).then_some(value);
            self.quiet_ticks = 0;
            self.failures = 0;
        }
    }

    // Called at 50 ms intervals. Six quiet ticks debounce rapid edits.
    pub(super) fn take_due(&mut self) -> Option<T> {
        self.quiet_ticks = self.quiet_ticks.saturating_add(1);
        if self.quiet_ticks >= 6 && self.failures < 3 {
            self.pending.take()
        } else { None }
    }

    pub(super) fn complete(&mut self, submitted: T, accepted: Option<T>) {
        if let Some(accepted) = accepted {
            self.saved = accepted.clone();
            if self.observed == submitted {
                self.observed = accepted;
                self.pending = None;
            } else if self.pending.as_ref() == Some(&self.saved) {
                self.pending = None;
            } else if self.pending.is_none() && self.observed != self.saved {
                self.pending = Some(self.observed.clone());
            }
            self.failures = 0;
        } else if self.observed == submitted {
            self.pending = Some(submitted);
            self.failures = self.failures.saturating_add(1);
            self.quiet_ticks = 0;
        }
    }

    pub(super) fn status(&self) -> &'static str {
        if self.failures >= 3 { "error" }
        else if self.pending.is_some() || self.observed != self.saved { "saving" }
        else { "saved" }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn due(queue: &mut AutosaveQueue<u16>) -> Option<u16> {
        for _ in 0..5 { assert_eq!(queue.take_due(), None); }
        queue.take_due()
    }
    #[test]
    fn hydration_and_unchanged_values_never_write() {
        let mut queue = AutosaveQueue::new(100);
        queue.observe(100);
        assert_eq!(due(&mut queue), None);
        assert_eq!(queue.status(), "saved");
    }
    #[test]
    fn continuous_slider_changes_coalesce_to_latest_value() {
        let mut queue = AutosaveQueue::new(100);
        for value in 101..=200 { queue.observe(value); assert_eq!(queue.take_due(), None); }
        for _ in 0..4 { assert_eq!(queue.take_due(), None); }
        assert_eq!(queue.take_due(), Some(200));
    }
    #[test]
    fn older_acknowledgement_cannot_clear_a_newer_change() {
        let mut queue = AutosaveQueue::new(100);
        queue.observe(150);
        assert_eq!(due(&mut queue), Some(150));
        queue.observe(200);
        queue.complete(150, Some(150));
        assert_eq!(queue.saved, 150);
        assert_eq!(queue.status(), "saving");
        assert_eq!(due(&mut queue), Some(200));
        queue.complete(200, Some(200));
        assert_eq!(queue.status(), "saved");
    }
    #[test]
    fn failures_retry_boundedly_and_a_new_edit_can_retry() {
        let mut queue = AutosaveQueue::new(100);
        queue.observe(150);
        for _ in 0..3 { assert_eq!(due(&mut queue), Some(150)); queue.complete(150, None); }
        assert_eq!(queue.saved, 100);
        assert_eq!(queue.status(), "error");
        for _ in 0..20 { assert_eq!(queue.take_due(), None); }
        queue.observe(200);
        assert_eq!(due(&mut queue), Some(200));
    }
    #[test]
    fn reverting_an_inflight_change_still_saves_the_revert() {
        let mut queue = AutosaveQueue::new(100);
        queue.observe(150);
        assert_eq!(due(&mut queue), Some(150));
        queue.observe(100);
        queue.complete(150, Some(150));
        // Observe again after completion: the old baseline is now dirty.
        // complete must queue it even though observe saw the earlier baseline.
        assert_eq!(queue.status(), "saving");
        assert_eq!(due(&mut queue), Some(100));
    }
}
