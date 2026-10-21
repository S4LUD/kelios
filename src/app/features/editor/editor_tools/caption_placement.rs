use super::*;

/// Manual captions are inserted into the first transcript by AddCaption.
/// Find a default slot on that lane without moving existing captions or media.
pub(super) fn next_slot(project: &ProjectManifest) -> Option<(u64, u64)> {
    let ticks = u64::from(project.timebase.ticks_per_second.max(1));
    let desired = ticks.saturating_mul(3).min(project.duration_ticks);
    if desired == 0 {
        return None;
    }
    let minimum = (ticks / 10).max(1).min(desired);
    let mut occupied = project.transcripts.first().map_or_else(Vec::new, |track| {
        track.segments.iter().map(|segment| (segment.start_ticks, segment.end_ticks)).collect::<Vec<_>>()
    });
    occupied.sort_unstable();
    let mut start = 0u64;
    for (next_start, next_end) in occupied {
        if next_end <= start {
            continue;
        }
        let gap = next_start.min(project.duration_ticks).saturating_sub(start);
        if gap >= minimum {
            return Some((start, start + desired.min(gap)));
        }
        start = start.max(next_end);
        if start >= project.duration_ticks {
            return None;
        }
    }
    // At the end of the video, a final caption may use the remaining tail.
    let remaining = project.duration_ticks.saturating_sub(start);
    (remaining >= minimum).then(|| (start, start + desired.min(remaining)))
}

pub(super) fn seconds_text(ticks: u64, ticks_per_second: u32) -> String {
    format!("{:.6}", ticks as f64 / f64::from(ticks_per_second.max(1)))
        .trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(project: &mut ProjectManifest, start: u64, end: u64) {
        project.apply_edit(EditOperation::AddCaption {
            start_ticks: start, end_ticks: end, text: "Same caption".into(),
        }).unwrap();
    }

    #[test]
    fn repeated_default_captions_are_adjacent_and_keep_duplicate_text() {
        let mut project = ProjectManifest::new("caption-slots", 10.0, 30);
        for expected in [(0, 3_000_000), (3_000_000, 6_000_000), (6_000_000, 9_000_000), (9_000_000, 10_000_000)] {
            assert_eq!(next_slot(&project), Some(expected));
            add(&mut project, expected.0, expected.1);
        }
        assert_eq!(next_slot(&project), None);
        assert_eq!(project.transcripts[0].segments.len(), 4);
        assert!(project.transcripts[0].segments.iter().all(|segment| segment.text() == "Same caption"));
    }

    #[test]
    fn existing_captions_are_not_moved_and_gaps_are_respected() {
        let mut project = ProjectManifest::new("caption-gaps", 12.0, 30);
        add(&mut project, 0, 3_000_000);
        add(&mut project, 4_000_000, 6_000_000);
        let original = project.clone();
        assert_eq!(next_slot(&project), Some((3_000_000, 4_000_000)));
        assert_eq!(project, original);
        // Prefer a full-size earlier empty gap when one exists.
        let mut project = ProjectManifest::new("early-gap", 12.0, 30);
        add(&mut project, 4_000_000, 6_000_000);
        assert_eq!(next_slot(&project), Some((0, 3_000_000)));
    }

    #[test]
    fn short_and_empty_videos_have_bounded_default_placement() {
        assert_eq!(next_slot(&ProjectManifest::new("short", 2.0, 30)), Some((0, 2_000_000)));
        assert_eq!(next_slot(&ProjectManifest::new("empty", 0.0, 30)), None);
        assert_eq!(seconds_text(3_000_001, 1_000_000), "3.000001");
        assert_eq!(seconds_text(0, 1_000_000), "0");
    }
}
