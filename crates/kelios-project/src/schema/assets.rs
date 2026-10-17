use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAsset {
    pub id: String,
    pub kind: AssetKind,
    /// User-facing filename retained independently from the portable path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// True when this image belongs to the Elements library rather than the
    /// general Media library. Asset kind alone cannot express that distinction.
    #[serde(default)]
    pub is_element: bool,
    /// App-owned shape rasters or derived audio, not reusable library entries.
    /// Shapes must be elements; generated audio uses normal audio tracks.
    #[serde(default)]
    pub generated: bool,
    /// Portable path relative to the project directory, always using `/`.
    pub relative_path: String,
    pub duration_ticks: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waveform: Option<AudioWaveform>,
}

/// Bounded, channel-combined min/max peaks used to draw an audio asset
/// without decoding it on every editor frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioWaveform {
    pub points_per_second: u32,
    pub peaks: Vec<WaveformPeak>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaveformPeak(pub i16, pub i16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Video,
    Audio,
    Captions,
    Image,
    Annotations,
}
