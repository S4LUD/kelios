//! Windows WASAPI audio backend and shared DSP.
//!
//! WASAPI system capture feeds the mixer directly. Microphone capture uses a
//! bounded queue and dedicated voice-processing worker before entering the
//! shared [`Mixer`]. Everything is normalized to 48 kHz float; the engine's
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

use crate::{MicrophoneCapture, VoiceProcessingHealth};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};

/// Mix rate every source is converted to.
mod capture;
mod devices;
mod mixer;
mod voice;

use capture::{CaptureContext, capture_with_retry};
#[cfg(test)]
use capture::{VoiceQueue, run_voice_processing};
pub use capture::{spawn_audio_capture, spawn_microphone_capture};
use devices::push_capped_scaled;
pub use devices::{
    AudioDevice, AudioSources, MicMeterHandle, list_devices, sample_input_level, spawn_mic_meter,
    spawn_system_meter,
};
#[cfg(test)]
use mixer::decayed_level;
pub use mixer::{AudioLevel, Mixer, SharedLevel, load_level, shared_level, to_mono_48k};
use mixer::{MAX_QUEUED_FRAMES, PcmConverter, RECOVERY_QUEUED_FRAMES, update_level};
pub use voice::{MIX_RATE, StereoFrame, VoiceProcessing};
use voice::{VOICE_QUEUE_CAPACITY, VoiceProcessor};

#[cfg(test)]
mod tests;
