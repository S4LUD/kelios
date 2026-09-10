//! macOS camera boundary.
//!
//! AVFoundation capture is the next native backend milestone. Keeping the
//! contract available now lets the complete desktop application compile and
//! makes camera absence a recoverable feature state rather than a build error.

use std::sync::{Arc, Mutex, atomic::AtomicBool};
use std::thread::JoinHandle;

#[path = "background.rs"]
mod background;
pub use background::{
    BackgroundEffect, BackgroundImage, BackgroundSettings, load_background_image,
    spawn_background_pipeline,
};

#[derive(Debug, Clone)]
pub struct CameraDevice {
    pub id: String,
    pub name: String,
}

pub fn list_cameras() -> Vec<CameraDevice> {
    Vec::new()
}

#[derive(Debug, Clone)]
pub struct CamFrame {
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub sequence: u64,
}

#[derive(Debug, Clone)]
pub struct CamRequest {
    pub device_id: Option<String>,
    pub target_width: u32,
    pub target_height: u32,
    pub mirror: bool,
    pub prefer_encoded: bool,
}

pub type CamSlot = Arc<Mutex<Option<CamFrame>>>;

pub fn resize_bgra_frame(frame: &CamFrame, width: u32, height: u32) -> Option<CamFrame> {
    if frame.width == 0
        || frame.height == 0
        || width == 0
        || height == 0
        || frame.data.len() != frame.width as usize * frame.height as usize * 4
    {
        return None;
    }
    let mut data = vec![0; width as usize * height as usize * 4];
    for y in 0..height {
        for x in 0..width {
            let sx = (x as u64 * frame.width as u64 / width as u64) as usize;
            let sy = (y as u64 * frame.height as u64 / height as u64) as usize;
            let src = (sy * frame.width as usize + sx) * 4;
            let dst = (y as usize * width as usize + x as usize) * 4;
            data[dst..dst + 4].copy_from_slice(&frame.data[src..src + 4]);
        }
    }
    Some(CamFrame {
        data: data.into(),
        width,
        height,
        sequence: frame.sequence,
    })
}

pub fn spawn_camera_capture(
    _request: CamRequest,
    _slot: CamSlot,
    _stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    None
}
