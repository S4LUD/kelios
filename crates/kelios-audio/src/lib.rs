//! Platform-neutral audio facade.

/// Health information for the real-time microphone cleanup worker.
///
/// Capture must never block on AI processing. If Windows has to discard stale
/// input to stay live, the lost duration is retained here so the UI can warn
/// the user instead of silently hiding degraded audio.
#[derive(Clone, Default)]
pub struct VoiceProcessingHealth {
    dropped_frames: std::sync::Arc<std::sync::atomic::AtomicU64>,
    reported_frames: std::sync::Arc<std::sync::atomic::AtomicU64>,
    overload_generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
    failure: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl VoiceProcessingHealth {
    pub(crate) fn report_overload(&self, frames: usize) {
        use std::sync::atomic::Ordering;
        self.dropped_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
        self.overload_generation.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn overload_generation(&self) -> u64 {
        use std::sync::atomic::Ordering;
        self.overload_generation.load(Ordering::Acquire)
    }

    pub(crate) fn report_failure(&self, message: impl Into<String>) {
        *self
            .failure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(message.into());
    }

    pub fn failure(&self) -> Option<String> {
        self.failure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn take_warning(&self) -> Option<String> {
        use std::sync::atomic::Ordering;
        let frames = self.dropped_frames.load(Ordering::Relaxed);
        let reported = self.reported_frames.swap(frames, Ordering::AcqRel);
        (frames > reported).then(|| {
            let newly_dropped = frames - reported;
            let milliseconds = newly_dropped.saturating_mul(1_000).div_ceil(48_000);
            format!(
                "Microphone cleanup briefly overloaded; approximately {milliseconds} ms of stale audio was replaced by silence."
            )
        })
    }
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
