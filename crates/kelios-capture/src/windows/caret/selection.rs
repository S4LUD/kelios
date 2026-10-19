//! Choose one geometry source without allowing an internal system caret to
//! overwrite focused-provider geometry between asynchronous responses.
use super::{
    TYPING_RECENCY_MS,
    caret_worker::{FocusKey, GeometrySample},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct CaretSelection {
    key: Option<FocusKey>,
    accessible: Option<GeometrySample>,
}

impl CaretSelection {
    pub fn select(
        &mut self,
        key: FocusKey,
        native: Option<(f32, f32)>,
        accessible: Option<GeometrySample>,
        now: Instant,
    ) -> Option<(f32, f32)> {
        if self.key != Some(key) {
            self.key = Some(key);
            self.accessible = None;
        }
        if let Some(sample) = accessible {
            self.accessible = Some(sample);
        }
        // Hold, not extrapolate, through brief provider gaps. Use the same
        // half-second window as typing activity, measured from the actual
        // request rather than when the cursor thread reads its cached reply.
        if let Some(sample) = self.accessible.filter(|sample| {
            now.saturating_duration_since(sample.sampled_at)
                <= Duration::from_millis(TYPING_RECENCY_MS)
        }) {
            return Some(sample.position);
        }
        self.accessible = None;
        native
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::CaptureRect;
    use super::*;

    fn key() -> FocusKey {
        FocusKey {
            window: 1,
            focus: 2,
            process: 3,
            bounds: CaptureRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
        }
    }
    fn sample(position: (f32, f32), at: Instant) -> GeometrySample {
        GeometrySample {
            position,
            sampled_at: at,
        }
    }

    #[test]
    fn fixed_native_anchor_never_overwrites_a_moving_provider_between_polls() {
        let mut selector = CaretSelection::default();
        let now = Instant::now();
        let anchor = Some((1159.0, 920.0)); // Normalized anchor in the reported recording.
        assert_eq!(selector.select(key(), anchor, None, now), anchor);
        for step in 1..=30 {
            let at = now + Duration::from_millis(step * 40);
            let moving = (1200.0 + step as f32 * 15.0, 868.0);
            assert_eq!(
                selector.select(key(), anchor, Some(sample(moving, at)), at),
                Some(moving)
            );
            // The old implementation returned the fixed native anchor here.
            for missing_ms in [16, 32] {
                assert_eq!(
                    selector.select(key(), anchor, None, at + Duration::from_millis(missing_ms)),
                    Some(moving)
                );
            }
        }
    }

    #[test]
    fn cached_samples_do_not_extend_the_hold_and_native_fallback_recovers_after_loss() {
        let mut selector = CaretSelection::default();
        let now = Instant::now();
        let accessible = sample((1700.0, 800.0), now);
        let native = Some((1100.0, 900.0));
        assert_eq!(
            selector.select(key(), native, Some(accessible), now),
            Some(accessible.position)
        );
        assert_eq!(
            selector.select(
                key(),
                native,
                Some(accessible),
                now + Duration::from_millis(149)
            ),
            Some(accessible.position)
        );
        assert_eq!(
            selector.select(key(), native, None, now + Duration::from_millis(500)),
            Some(accessible.position)
        );
        assert_eq!(
            selector.select(key(), native, None, now + Duration::from_millis(501)),
            native
        );
        assert_eq!(
            selector.select(key(), None, None, now + Duration::from_millis(502)),
            None
        );
    }

    #[test]
    fn wraps_reversals_and_real_returns_to_the_old_anchor_are_not_filtered() {
        let mut selector = CaretSelection::default();
        let now = Instant::now();
        for (step, position) in [
            (1800.0, 800.0),
            (1200.0, 830.0),
            (1600.0, 830.0),
            (1159.0, 920.0),
        ]
        .into_iter()
        .enumerate()
        {
            let at = now + Duration::from_millis(step as u64 * 40);
            assert_eq!(
                selector.select(key(), Some((1159.0, 920.0)), Some(sample(position, at)), at),
                Some(position)
            );
        }
    }

    #[test]
    fn focus_window_process_bounds_and_explicit_clear_drop_the_previous_position() {
        let now = Instant::now();
        for changed in [
            FocusKey { window: 9, ..key() },
            FocusKey { focus: 9, ..key() },
            FocusKey {
                process: 9,
                ..key()
            },
            FocusKey {
                bounds: CaptureRect {
                    x: -1920,
                    ..key().bounds
                },
                ..key()
            },
        ] {
            let mut selector = CaretSelection::default();
            selector.select(key(), None, Some(sample((1700.0, 800.0), now)), now);
            assert_eq!(
                selector.select(changed, Some((100.0, 200.0)), None, now),
                Some((100.0, 200.0))
            );
        }
        let mut selector = CaretSelection::default();
        selector.select(key(), None, Some(sample((1700.0, 800.0), now)), now);
        selector = Default::default();
        assert_eq!(selector.select(key(), None, None, now), None);
    }
}
