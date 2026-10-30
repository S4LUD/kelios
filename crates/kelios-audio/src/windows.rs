//! Windows WASAPI audio backend and shared DSP.
//!
//! WASAPI system and raw microphone capture feed the shared [`Mixer`].
//! DeepFilterNet3 is applied to saved microphone audio after capture stops.
//! Everything is normalized to 48 kHz float; the engine's
//! monotonic clock paces the mix and missing packets become silence.
//!
//! Device code is Windows-only; the [`Mixer`] and [`to_mono_48k`] converter
//! are pure and unit-tested on any platform.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use tracing::{info, warn};
use wasapi::{AudioCaptureClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use crate::{MicrophoneCapture, VoiceProcessingHealth, NoiseSuppression};


/// Mix rate every source is converted to.
mod capture;
mod devices;
mod mixer;
mod voice;
mod deep_filter;
mod offline;
pub use offline::{process_recorded_microphone, process_recorded_microphone_controlled, process_microphone_sample, microphone_sample_wav};

use capture::{CaptureContext, capture_with_retry};
pub use capture::{spawn_audio_capture, spawn_microphone_capture,spawn_live_audio_capture,LiveAudioCapture};
use devices::push_capped_scaled;
pub use devices::{
    AudioDevice, AudioSources, MicMeterHandle, list_devices, try_list_devices, sample_input_level, spawn_mic_meter,
    spawn_system_meter,
};
#[cfg(test)]
use mixer::decayed_level;
pub use mixer::{AudioLevel, Mixer, SharedLevel, load_level, shared_level, to_mono_48k};
use mixer::{MAX_QUEUED_FRAMES, PcmConverter, RECOVERY_QUEUED_FRAMES, update_level};
pub use voice::{MIX_RATE, StereoFrame, VoiceProcessing};
use voice::VoiceProcessor;

#[cfg(test)]
mod tests;
