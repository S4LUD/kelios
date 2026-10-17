use super::*;

impl ProjectManifest {
    pub(super) fn unique_track_id(&self, base: &str) -> String {
        (1u64..)
            .map(|sequence| format!("track-{base}-{sequence}"))
            .find(|candidate| self.tracks.iter().all(|track| track.id != *candidate))
            .expect("finite project cannot exhaust track IDs")
    }

    pub(super) fn unique_clip_id(&self, base: &str) -> String {
        (1u64..)
            .map(|sequence| format!("{base}-{sequence}"))
            .find(|candidate| {
                self.tracks
                    .iter()
                    .all(|track| track.clips.iter().all(|clip| clip.id != *candidate))
            })
            .expect("finite project cannot exhaust clip IDs")
    }

    pub(super) fn clip_position(&self, clip_id: &str) -> Result<(usize, usize), ProjectEditError> {
        self.tracks
            .iter()
            .enumerate()
            .find_map(|(track_index, track)| {
                track
                    .clips
                    .iter()
                    .position(|clip| clip.id == clip_id)
                    .map(|clip_index| (track_index, clip_index))
            })
            .ok_or(ProjectEditError::ClipNotFound)
    }

    pub(super) fn clip_mut(
        &mut self,
        clip_id: &str,
    ) -> Result<&mut TimelineClip, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        Ok(&mut self.tracks[track_index].clips[clip_index])
    }

    pub(super) fn clip_asset_kind(&self, clip_id: &str) -> Result<AssetKind, ProjectEditError> {
        let (track_index, clip_index) = self.clip_position(clip_id)?;
        let asset_id = &self.tracks[track_index].clips[clip_index].asset_id;
        self.assets
            .iter()
            .find(|asset| asset.id == *asset_id)
            .map(|asset| asset.kind)
            .ok_or(ProjectEditError::ClipNotFound)
    }

    pub(super) fn unique_split_id(&self, source_id: &str) -> String {
        (1u64..)
            .map(|sequence| format!("{source_id}-split-{sequence}"))
            .find(|candidate| {
                self.tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .all(|clip| clip.id != *candidate)
            })
            .expect("finite project cannot exhaust split IDs")
    }
}

pub(super) fn pack_track_clips(clips: &mut [TimelineClip]) -> Result<(), ProjectEditError> {
    let mut cursor = 0u64;
    for clip in clips {
        clip.timeline_start_ticks = cursor;
        cursor = cursor
            .checked_add(clip.duration_ticks)
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
        cursor = cursor.checked_add(clip.transition_out.filter(|effect| effect.inserted).map_or(0, |effect| effect.duration_ticks))
            .ok_or(ProjectEditError::ArithmeticOverflow)?;
    }
    Ok(())
}

pub(super) fn add_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_add(delta as u64)
            .ok_or(ProjectEditError::ArithmeticOverflow)
    } else {
        value
            .checked_sub(delta.unsigned_abs())
            .ok_or(ProjectEditError::EditOutsideBounds)
    }
}

pub(super) fn remap_speed_tick(
    tick: u64,
    start: u64,
    end: u64,
    new_duration: u64,
    delta: i64,
) -> Result<u64, ProjectEditError> {
    if tick <= start {
        Ok(tick)
    } else if tick >= end {
        add_signed(tick, delta)
    } else {
        let offset = u128::from(tick - start) * u128::from(new_duration) / u128::from(end - start);
        start
            .checked_add(u64::try_from(offset).map_err(|_| ProjectEditError::ArithmeticOverflow)?)
            .ok_or(ProjectEditError::ArithmeticOverflow)
    }
}

pub(super) fn subtract_signed(value: u64, delta: i64) -> Result<u64, ProjectEditError> {
    if delta >= 0 {
        value
            .checked_sub(delta as u64)
            .ok_or(ProjectEditError::EditOutsideBounds)
    } else {
        value
            .checked_add(delta.unsigned_abs())
            .ok_or(ProjectEditError::ArithmeticOverflow)
    }
}
