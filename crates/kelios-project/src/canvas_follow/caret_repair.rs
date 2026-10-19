//! Conservative repair of repeated system-anchor returns in retained metadata.
//! This never edits source events or invents missing caret positions. It only
//! holds a usable caret when a specific corruption signature is established.
use super::*;

struct Episode {
    from: u64,
    until: u64,
    anchor: (u16, u16),
}

#[derive(Default)]
pub(super) struct AnchorRepair {
    episodes: Vec<Episode>,
}

impl AnchorRepair {
    pub fn new(events: &[InteractionEvent], tps: u64) -> Self {
        let mut episodes = Vec::new();
        let mut burst = Vec::new();
        let mut last_caret = None;
        for event in events {
            // A deliberate click may move the insertion point to an old anchor.
            // Never carry a repair across that explicit focus change or idle.
            if matches!(
                event.kind,
                InteractionKind::Click | InteractionKind::PointerDown
            ) || last_caret.is_some_and(|last| event.at_ticks.saturating_sub(last) > tps * 4 / 5)
            {
                if let Some(episode) = identify(&burst, tps) {
                    episodes.push(episode);
                }
                burst.clear();
                last_caret = None;
            }
            if event.kind == InteractionKind::CaretActivity {
                burst.push(event);
                last_caret = Some(event.at_ticks);
            }
        }
        if let Some(episode) = identify(&burst, tps) {
            episodes.push(episode);
        }
        Self { episodes }
    }

    pub fn accepts(&self, event: InteractionEvent) -> bool {
        let index = self
            .episodes
            .partition_point(|episode| episode.from <= event.at_ticks);
        !index
            .checked_sub(1)
            .and_then(|index| self.episodes.get(index))
            .is_some_and(|episode| {
                event.at_ticks <= episode.until && (event.x, event.y) == episode.anchor
            })
    }
}

fn identify(events: &[&InteractionEvent], tps: u64) -> Option<Episode> {
    // A majority vote avoids a per-coordinate histogram even for recordings
    // approaching the interaction budget. A second pass verifies the majority.
    let mut candidate = (0, 0);
    let mut balance = 0usize;
    for event in events {
        let position = (event.x, event.y);
        if balance == 0 {
            candidate = position;
            balance = 1;
        } else if position == candidate {
            balance += 1;
        } else {
            balance -= 1;
        }
    }
    let is_anchor = |event: &&InteractionEvent| (event.x, event.y) == candidate;
    let count = events.iter().filter(|event| is_anchor(event)).count();
    if count < 8 || count * 5 < events.len() * 4 {
        return None;
    }
    let moving = events.iter().find(|event| !is_anchor(event))?;
    // Startup timing is not evidence of bad geometry. The repeated, distinct
    // excursions and rapid returns below establish the signature, even when
    // the first usable caret arrives immediately after typing starts.
    let mut distinct = Vec::with_capacity(3);
    for triple in events.windows(3) {
        let [before, point, after] = [triple[0], triple[1], triple[2]];
        // The observed bad anchor sits below the actual text lines and is
        // restored within one or two recorded frames. A normal horizontal
        // reversal, wrap, single spike or steady new caret is not this pattern.
        if (before.x, before.y) == candidate
            && (after.x, after.y) == candidate
            && point.y.saturating_add(100) < candidate.1
            && point.at_ticks.saturating_sub(before.at_ticks) <= tps / 10
            && after.at_ticks.saturating_sub(point.at_ticks) <= tps / 10
            && !distinct.contains(&(point.x, point.y))
        {
            distinct.push((point.x, point.y));
            if distinct.len() == 3 {
                break;
            }
        }
    }
    (distinct.len() == 3).then(|| Episode {
        from: moving.at_ticks,
        until: events.last().unwrap().at_ticks,
        anchor: candidate,
    })
}
