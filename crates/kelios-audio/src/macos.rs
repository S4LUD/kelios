//! macOS microphone capture through CoreAudio and system-audio capture through
//! ScreenCaptureKit. Both sources are normalized to the engine's 48 kHz stereo
//! media clock before entering the shared mixer.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use cpal::{
    SampleFormat, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use screencapturekit::prelude::*;
use tracing::{info, warn};

use crate::{MicrophoneCapture, VoiceProcessingHealth};

mod capture;
mod devices;
mod dsp;

pub use capture::{spawn_audio_capture, spawn_microphone_capture};
use devices::push_capped_scaled;
pub use devices::{
    AudioDevice, AudioSources, MicMeterHandle, list_devices, sample_input_level, spawn_mic_meter,
    spawn_system_meter,
};
pub use dsp::{
    AudioLevel, MIX_RATE, Mixer, SharedLevel, StereoFrame, VoiceProcessing, load_level,
    shared_level,
};
#[cfg(test)]
use dsp::{MAX_QUEUED_FRAMES, RECOVERY_QUEUED_FRAMES, decayed_level};
use dsp::{VoiceProcessor, update_level};

#[cfg(test)]
mod tests;
