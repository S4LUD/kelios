use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordingSourceTime {
    pub timeline_start_ticks: u64,
    pub timeline_end_ticks: u64,
    pub source_start_ticks: u64,
    pub source_ticks: u64,
}

impl ProjectManifest {
    /// Adds an initial full-length recording track at timeline zero.
    pub fn add_recording_track(&mut self, kind: TrackKind, relative_path: impl Into<String>) {
        let stable_name = kind.stable_name();
        let asset_id = format!("asset-{stable_name}");
        let track_id = format!("track-{stable_name}");
        let clip_id = format!("clip-{stable_name}");
        if kind == TrackKind::Screen && self.recording_source_asset_id.is_none() {
            self.recording_source_asset_id = Some(asset_id.clone());
        }
        self.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: kind.asset_kind(),
            display_name: None,
            is_element: false,
            generated: false,
            relative_path: relative_path.into(),
            duration_ticks: self.duration_ticks,
            waveform: None,
        });
        self.tracks.push(ProjectTrack {
            id: track_id,
            kind,
            name: kind.display_name().to_owned(),
            muted: false,
            clips: vec![TimelineClip {
                id: clip_id,
                asset_id,
                timeline_start_ticks: 0,
                source_start_ticks: 0,
                duration_ticks: self.duration_ticks,
                source_duration_ticks: None,
                speed_milli: 1_000,
                visual: VisualAdjustment::default(),
                audio: AudioAdjustment::default(),
                transition_out: None,
            }],
        });
    }

    /// Adds the audio stream embedded in a combined screen recording. The
    /// audio asset deliberately points at the same container as the screen
    /// asset; its distinct asset type lets the editor expose an audio lane
    /// without pretending the user recorded a separate stem.
    pub fn add_embedded_audio_track(
        &mut self,
        relative_path: impl Into<String>,
        waveform: Option<AudioWaveform>,
    ) {
        let kind = TrackKind::SystemAudio;
        let stable_name = "embedded_audio";
        let asset_id = format!("asset-{stable_name}");
        self.assets.push(ProjectAsset {
            id: asset_id.clone(),
            kind: AssetKind::Audio,
            display_name: None,
            is_element: false,
            generated: false,
            relative_path: relative_path.into(),
            duration_ticks: self.duration_ticks,
            waveform,
        });
        self.tracks.push(ProjectTrack {
            id: format!("track-{stable_name}"),
            kind,
            name: String::from("Mixed audio"),
            muted: false,
            clips: vec![TimelineClip {
                id: format!("clip-{stable_name}"),
                asset_id,
                timeline_start_ticks: 0,
                source_start_ticks: 0,
                duration_ticks: self.duration_ticks,
                source_duration_ticks: None,
                speed_milli: 1_000,
                visual: VisualAdjustment::default(),
                audio: AudioAdjustment::default(),
                transition_out: None,
            }],
        });
    }

    /// Resolves project time through the active original-screen clip. A
    /// missing result intentionally means that imported primary media is
    /// active and recording-only overlays must be hidden.
    pub fn recording_source_time_at(&self, timeline_ticks: u64) -> Option<RecordingSourceTime> {
        let owner = self.recording_source_asset_id.as_deref()?;
        let clip = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)?
            .clips
            .iter()
            .find(|clip| {
                clip.asset_id == owner
                    && timeline_ticks >= clip.timeline_start_ticks
                    && timeline_ticks
                        < clip
                            .timeline_start_ticks
                            .saturating_add(clip.duration_ticks)
            })?;
        let timeline_end_ticks = clip
            .timeline_start_ticks
            .saturating_add(clip.duration_ticks);
        Some(RecordingSourceTime {
            timeline_start_ticks: clip.timeline_start_ticks,
            timeline_end_ticks,
            source_start_ticks: clip.source_start_ticks,
            source_ticks: clip
                .source_start_ticks
                .saturating_add(clip.source_offset_at(timeline_ticks - clip.timeline_start_ticks)),
        })
    }

    /// Projects immutable source interaction metadata into the edited
    /// timeline. Splits and reordered source ranges therefore preserve cursor
    /// and click timing without mutating the captured data.
    pub fn timeline_recording_interactions(&self) -> Vec<InteractionEvent> {
        let Some(owner) = self.recording_source_asset_id.as_deref() else {
            return Vec::new();
        };
        let Some(screen) = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
        else {
            return Vec::new();
        };
        let mut projected = Vec::new();
        for clip in screen.clips.iter().filter(|clip| clip.asset_id == owner) {
            // A trim/reorder must inherit the source gate even if its toggle
            // happened before the retained range.
            if let Some(gate) = self.interactions.iter().rev().find(|event| {
                event.at_ticks <= clip.source_start_ticks && event.kind.smart_zoom_state().is_some()
            }) {
                projected.push(InteractionEvent {at_ticks:clip.timeline_start_ticks,..*gate});
            }
            let source_end = clip
                .source_start_ticks
                .saturating_add(clip.source_duration_ticks());
            let timeline_end = clip
                .timeline_start_ticks
                .saturating_add(clip.duration_ticks);
            if let Some(cursor) =
                interpolated_cursor_at(&self.interactions, clip.source_start_ticks)
            {
                projected.push(InteractionEvent {
                    at_ticks: clip.timeline_start_ticks,
                    kind: InteractionKind::CursorMove,
                    x: (cursor.x * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    y: (cursor.y * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    cursor: cursor.cursor,
                });
            }
            projected.extend(
                self.interactions
                    .iter()
                    .filter(|event| {
                        event.at_ticks >= clip.source_start_ticks && event.at_ticks < source_end
                    })
                    .map(|event| InteractionEvent {
                        at_ticks: clip.timeline_start_ticks.saturating_add(
                            clip.timeline_offset_at(event.at_ticks - clip.source_start_ticks),
                        ),
                        ..*event
                    }),
            );
            if clip.duration_ticks > 1
                && let Some(cursor) =
                    interpolated_cursor_at(&self.interactions, source_end.saturating_sub(1))
            {
                projected.push(InteractionEvent {
                    at_ticks: timeline_end.saturating_sub(1),
                    kind: InteractionKind::CursorMove,
                    x: (cursor.x * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    y: (cursor.y * 10_000.0).round().clamp(0.0, 10_000.0) as u16,
                    cursor: cursor.cursor,
                });
            }
        }
        projected.sort_by_key(|event| event.at_ticks);
        projected.dedup();
        projected
    }

    pub fn timeline_recording_ranges(&self) -> Vec<(u64, u64)> {
        let Some(owner) = self.recording_source_asset_id.as_deref() else {
            return Vec::new();
        };
        self.tracks
            .iter()
            .find(|track| track.kind == TrackKind::Screen)
            .into_iter()
            .flat_map(|track| &track.clips)
            .filter(|clip| clip.asset_id == owner)
            .map(|clip| {
                (
                    clip.timeline_start_ticks,
                    clip.timeline_start_ticks
                        .saturating_add(clip.duration_ticks),
                )
            })
            .collect()
    }

    pub fn timeline_auto_zoom(&self) -> Option<AutoZoomPlan> {
        if self.canvas_follow_active() {return None;}
        self.edited_timeline_auto_zoom()
    }

    pub fn set_track_waveform(&mut self, kind: TrackKind, waveform: AudioWaveform) {
        let asset_id = format!("asset-{}", kind.stable_name());
        if let Some(asset) = self.assets.iter_mut().find(|asset| asset.id == asset_id) {
            asset.waveform = Some(waveform);
        }
    }

    /// Preserves how the live camera bubble was framed when its clean camera
    /// stream is stored as a separate editor track.
    pub fn set_camera_mask(&mut self, mask: VisualMask) {
        if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
        {
            for clip in &mut track.clips {
                clip.visual.mask = mask;
            }
        }
    }

    pub fn set_camera_composition(&mut self, composition: Option<CompositionRect>) {
        if let Some(track) = self
            .tracks
            .iter_mut()
            .find(|track| track.kind == TrackKind::Camera)
        {
            for clip in &mut track.clips {
                clip.visual.composition = composition;
            }
        }
    }
}
