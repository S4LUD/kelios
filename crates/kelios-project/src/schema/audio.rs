use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioAdjustment {
    /// Linear gain where 1000 represents unity gain.
    pub gain_milli: u16,
    pub muted: bool,
    /// Non-destructive fades measured in project timeline ticks.
    #[serde(default)]
    pub fade_in_ticks: u64,
    #[serde(default)]
    pub fade_out_ticks: u64,
}

impl Default for AudioAdjustment {
    fn default() -> Self {
        Self {
            gain_milli: 1_000,
            muted: false,
            fade_in_ticks: 0,
            fade_out_ticks: 0,
        }
    }
}

impl ProjectManifest {
    /// Imported video sound follows its owning clip without a duplicate,
    /// independently editable audio timeline that could drift after cuts.
    pub fn imported_video_audio_asset(&self, video_id: &str) -> Option<&ProjectAsset> {
        let video = self.assets.iter().find(|asset| {
            asset.id == video_id
                && asset.kind == AssetKind::Video
                && asset.display_name.is_some()
                && !asset.is_element
        })?;
        self.assets.iter().find(|asset| {
            asset.kind == AssetKind::Audio
                && asset.display_name.is_none()
                && asset.relative_path == video.relative_path
        })
    }

    pub fn register_imported_video_audio(
        &mut self,
        video_id: &str,
        waveform: Option<AudioWaveform>,
    ) {
        if self.imported_video_audio_asset(video_id).is_some() {
            return;
        }
        let Some(video) = self
            .assets
            .iter()
            .find(|asset| asset.id == video_id && asset.kind == AssetKind::Video)
            .cloned()
        else {
            return;
        };
        let mut id = format!("{}-embedded-audio", video.id);
        while self.assets.iter().any(|asset| asset.id == id) {
            id.push('-');
        }
        self.assets.push(ProjectAsset {
            id,
            kind: AssetKind::Audio,
            display_name: None,
            is_element: false,
            generated: false,
            relative_path: video.relative_path,
            duration_ticks: video.duration_ticks,
            waveform,
        });
    }

    pub fn clip_has_audio(&self, clip_id: &str) -> bool {
        self.tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == clip_id)
            .is_some_and(|clip| {
                self.assets
                    .iter()
                    .any(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Audio)
                    || self.imported_video_audio_asset(&clip.asset_id).is_some()
            })
    }

    pub fn audio_clips(&self) -> Vec<(&ProjectTrack, &TimelineClip, &ProjectAsset)> {
        let mut result = Vec::new();
        for track in &self.tracks {
            for clip in &track.clips {
                if matches!(
                    track.kind,
                    TrackKind::Microphone
                        | TrackKind::SystemAudio
                        | TrackKind::Audio
                        | TrackKind::SoundEffects
                        | TrackKind::GeneratedVoice
                ) {
                    if let Some(asset) = self
                        .assets
                        .iter()
                        .find(|asset| asset.id == clip.asset_id && asset.kind == AssetKind::Audio)
                    {
                        result.push((track, clip, asset));
                    }
                } else if matches!(track.kind, TrackKind::Screen | TrackKind::Media) {
                    if let Some(asset) = self.imported_video_audio_asset(&clip.asset_id) {
                        result.push((track, clip, asset));
                    }
                }
            }
        }
        result
    }
}
