//! Windows Media Foundation camera backend.
//!
//! No third-party capture libraries: devices are enumerated and read
//! through the OS MediaFoundation API via the official `windows` bindings
//! (the same approach as `kelios-capture`). Only raw uncompressed formats
//! are accepted (RGB32, else YUY2 with a hand-rolled converter), so no
//! JPEG decoder dependency is needed either.
//!
//! A capture thread keeps only the newest frame in a shared slot
//! (latest-wins, never blocks the recording pipeline) pre-scaled to the
//! PiP output size. A missing/busy device fails the *camera*, never the
//! recording.

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

use anyhow::{Context, Result, bail};
use tracing::{info, warn};

use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::*,
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
        },
    },
    core::*,
};

#[path = "background.rs"]
mod background;
pub use background::{
    BackgroundEffect, BackgroundImage, BackgroundSettings, CameraEffects, load_background_image,
    spawn_background_pipeline,
};

mod capture;
mod devices;
mod format;

use capture::NativeFormat;
pub use capture::{CamFrame, CamRequest, CamSlot, resize_bgra_frame, spawn_camera_capture};
pub use devices::{CameraDevice, list_cameras};
use devices::{FIRST_VIDEO, TYPE_CHANGED, enumerate, get_string};
#[cfg(test)]
use format::{NativeCandidate, nv12_to_bgra, rgb32_to_bgra, scale_bgra_bilinear, yuy2_to_bgra};
use format::{
    collect_candidates, current_format, decode_frame, native_media_type, pick_best,
    processing_reader, rgb_request, scale_native_bilinear,
};

#[cfg(test)]
mod tests;
