//! Platform-neutral audio facade.
mod speech_activity;
pub use speech_activity::quiet_voice_ranges;

/// Stable provider identifiers for saved settings. Adding another local model
/// does not require changing the independent Off/Standard/Studio voice modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NoiseSuppression {
    Rnnoise,
    #[default]
    DeepFilterNet3,
}
impl NoiseSuppression {
    pub fn from_id(value: &str) -> Option<Self> {
        match value { "rnnoise" => Some(Self::Rnnoise), "deepfilternet3" => Some(Self::DeepFilterNet3), _ => None }
    }
}

/// Compatibility diagnostics for microphone capture. Windows capture no longer
/// runs neural cleanup or a fallback queue; post-processing errors are returned
/// with the saved recording instead.
#[derive(Clone, Default)]
pub struct VoiceProcessingHealth;
impl VoiceProcessingHealth {
    pub fn failure(&self) -> Option<String> { None }
    pub fn take_warning(&self) -> Option<String> { None }
}

/// Threads and diagnostics owned by one microphone capture session.
pub struct MicrophoneCapture {
    pub joins: Vec<std::thread::JoinHandle<()>>,
    pub health: VoiceProcessingHealth,
}

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "windows")]
pub use windows::*;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
compile_error!("kelios-audio currently supports Windows and macOS only");
