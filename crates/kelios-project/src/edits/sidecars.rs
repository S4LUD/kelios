use super::*;

impl ProjectManifest {
    pub(super) fn edit_changes_screen_timing(&self, operation: &EditOperation) -> bool {
        match operation {
            EditOperation::TransformSelection {ids,..} | EditOperation::DeleteSelection {ids} => self.tracks.iter()
                .filter(|track|track.kind==TrackKind::Screen)
                .flat_map(|track|&track.clips).any(|clip|ids.contains(&clip.id)),
            EditOperation::TrimStart { clip_id, .. }
            | EditOperation::TrimEnd { clip_id, .. }
            | EditOperation::Split { clip_id, .. }
            | EditOperation::Move { clip_id, .. }
            | EditOperation::SetClipSpeed { clip_id, .. }
            | EditOperation::DeleteClip { clip_id }
            | EditOperation::DuplicateVideo { clip_id } => self
                .clip_position(clip_id)
                .is_ok_and(|(track, _)| self.tracks[track].kind == TrackKind::Screen),
            EditOperation::StitchTrack { track_id } => self
                .tracks
                .iter()
                .any(|track| track.id == *track_id && track.kind == TrackKind::Screen),
            EditOperation::SetTrackSpeed { track_id, .. } => self
                .tracks
                .iter()
                .any(|track| track.id == *track_id && track.kind == TrackKind::Screen),
            _ => false,
        }
    }

    /// Camera, microphone, system-audio, and annotation files share the
    /// original screen capture clock. Mirror the edited original-screen
    /// ranges into those sidecar lanes while leaving imported tracks alone.
    pub(super) fn sync_recording_sidecars(&mut self) {
        let Some(owner) = self.recording_source_asset_id.clone() else {
            return;
        };
        let source_clips = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
            .map(|track| {
                track
                    .clips
                    .iter()
                    .filter(|clip| clip.asset_id == owner)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let asset_durations = self
            .assets
            .iter()
            .map(|asset| (asset.id.clone(), asset.duration_ticks))
            .collect::<std::collections::HashMap<_, _>>();
        for track in &mut self.tracks {
            if !matches!(
                track.kind,
                TrackKind::Camera
                    | TrackKind::Microphone
                    | TrackKind::SystemAudio
                    | TrackKind::Annotations
            ) {
                continue;
            }
            let Some(default_clip) = track.clips.first().cloned() else {
                continue;
            };
            let asset_id = default_clip.asset_id.clone();
            let asset_duration = asset_durations.get(&asset_id).copied().unwrap_or(0);
            let previous = track.clips.clone();
            if track.kind == TrackKind::Camera {
                let track_id = track.id.clone();
                // Camera clips encode recorded placement/shape and visibility
                // intervals. Intersect each interval with the edited screen
                // source ranges instead of stretching one layout over a clip.
                track.clips = source_clips
                    .iter()
                    .flat_map(|screen| {
                        let track_id = &track_id;
                        let screen_start = screen.source_start_ticks;
                        let screen_end = screen_start
                            .saturating_add(screen.source_duration_ticks())
                            .min(asset_duration);
                        previous
                            .iter()
                            .enumerate()
                            .filter_map(move |(index, layout)| {
                                let start = screen_start.max(layout.source_start_ticks);
                                let end = screen_end.min(
                                    layout
                                        .source_start_ticks
                                        .saturating_add(layout.source_duration_ticks()),
                                );
                                if end <= start {
                                    return None;
                                }
                                let offset = screen.timeline_offset_at(start - screen_start);
                                let end_offset = screen.timeline_offset_at(end - screen_start);
                                let duration = end_offset.saturating_sub(offset);
                                if duration == 0 {
                                    return None;
                                }
                                let mut linked = layout.clone();
                                linked.id =
                                    format!("{track_id}-linked-{}-layout-{index}", screen.id);
                                linked.timeline_start_ticks =
                                    screen.timeline_start_ticks.saturating_add(offset);
                                linked.source_start_ticks = start;
                                linked.duration_ticks = duration;
                                linked.source_duration_ticks = Some(end - start);
                                linked.speed_milli = screen.speed_milli;
                                linked.transition_out = None;
                                Some(linked)
                            })
                    })
                    .collect();
                continue;
            }
            track.clips = source_clips
                .iter()
                .filter_map(|screen_clip| {
                    let available = asset_duration.saturating_sub(screen_clip.source_start_ticks);
                    let source_duration = screen_clip.source_duration_ticks().min(available);
                    let duration_ticks = screen_clip.timeline_offset_at(source_duration);
                    if duration_ticks == 0 {
                        return None;
                    }
                    let mut linked = previous
                        .iter()
                        .find(|clip| {
                            let end = clip
                                .source_start_ticks
                                .saturating_add(clip.source_duration_ticks());
                            screen_clip.source_start_ticks >= clip.source_start_ticks
                                && screen_clip.source_start_ticks < end
                        })
                        .cloned()
                        .unwrap_or_else(|| default_clip.clone());
                    linked.id = format!("{}-linked-{}", track.id, screen_clip.id);
                    linked.asset_id = asset_id.clone();
                    linked.timeline_start_ticks = screen_clip.timeline_start_ticks;
                    linked.source_start_ticks = screen_clip.source_start_ticks;
                    linked.duration_ticks = duration_ticks;
                    linked.source_duration_ticks = Some(source_duration);
                    linked.speed_milli = screen_clip.speed_milli;
                    linked.transition_out = None;
                    linked.audio.fade_in_ticks = linked.audio.fade_in_ticks.min(duration_ticks);
                    linked.audio.fade_out_ticks = linked.audio.fade_out_ticks.min(duration_ticks);
                    if linked
                        .audio
                        .fade_in_ticks
                        .saturating_add(linked.audio.fade_out_ticks)
                        > duration_ticks
                    {
                        linked.audio.fade_out_ticks =
                            duration_ticks.saturating_sub(linked.audio.fade_in_ticks);
                    }
                    Some(linked)
                })
                .collect();
        }
    }
}
