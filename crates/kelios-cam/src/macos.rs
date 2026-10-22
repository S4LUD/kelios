//! macOS camera capture through AVFoundation (via `nokhwa`).

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;

use anyhow::{Context, Result};
use nokhwa::{
    Camera,
    pixel_format::RgbAFormat,
    query,
    utils::{ApiBackend, CameraIndex, RequestedFormat, RequestedFormatType},
};
use tracing::{info, warn};

#[path = "background.rs"]
mod background;
pub use background::{
    BackgroundEffect, BackgroundImage, BackgroundSettings, CameraEffects, load_background_image,
    spawn_background_pipeline,
};

#[derive(Debug, Clone)]
pub struct CameraDevice {
    pub id: String,
    pub name: String,
}

pub fn list_cameras() -> Vec<CameraDevice> {
    query(ApiBackend::AVFoundation)
        .unwrap_or_default()
        .into_iter()
        .map(|camera| CameraDevice {
            id: camera.index().to_string(),
            name: camera.human_name(),
        })
        .collect()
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
    if frame.data.chunks_exact(4).any(|p|p[3]!=255){return crate::alpha::resize(frame,width,height);}
    let data = scale_aspect_fill(&frame.data, frame.width, frame.height, width, height, false);
    Some(CamFrame {
        data: data.into(),
        width,
        height,
        sequence: frame.sequence,
    })
}

pub fn spawn_camera_capture(
    request: CamRequest,
    slot: CamSlot,
    stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    match std::thread::Builder::new()
        .name("kelios-cam-macos".into())
        .spawn(move || {
            if let Err(error) = run_capture(&request, slot, &stop) {
                warn!("camera capture unavailable: {error:#}");
            }
        }) {
        Ok(join) => Some(join),
        Err(error) => {
            warn!("failed to spawn camera thread: {error}");
            None
        }
    }
}

fn run_capture(request: &CamRequest, slot: CamSlot, stop: &AtomicBool) -> Result<()> {
    let devices = query(ApiBackend::AVFoundation).context("could not enumerate cameras")?;
    let selected = request
        .device_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .and_then(|id| {
            devices
                .iter()
                .find(|camera| camera.index().to_string() == id)
        })
        .or_else(|| devices.first())
        .context("no camera is available")?;
    let index: CameraIndex = selected.index().clone();
    let format = RequestedFormat::new::<RgbAFormat>(RequestedFormatType::AbsoluteHighestFrameRate);
    let mut camera = Camera::with_backend(index, format, ApiBackend::AVFoundation)
        .context("camera is busy, unavailable, or permission was denied")?;
    camera
        .open_stream()
        .context("could not start camera stream")?;
    info!("camera live: {}", selected.human_name());

    let width = request.target_width.max(64);
    let height = request.target_height.max(36);
    let mut sequence = 0u64;
    let mut failures = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let buffer = match camera.frame() {
            Ok(buffer) => buffer,
            Err(error) => {
                failures += 1;
                if failures > 20 {
                    return Err(error).context("camera stopped responding");
                }
                continue;
            }
        };
        failures = 0;
        let rgba = match buffer.decode_image::<RgbAFormat>() {
            Ok(image) => image,
            Err(error) => {
                warn!("could not decode camera frame: {error}");
                continue;
            }
        };
        let (source_width, source_height) = rgba.dimensions();
        let mut bgra = rgba.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        sequence = sequence.saturating_add(1);
        let data = scale_aspect_fill(
            &bgra,
            source_width,
            source_height,
            width,
            height,
            request.mirror,
        );
        *slot.lock().unwrap_or_else(|value| value.into_inner()) = Some(CamFrame {
            data: data.into(),
            width,
            height,
            sequence,
        });
    }
    Ok(())
}

fn scale_aspect_fill(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
    mirror: bool,
) -> Vec<u8> {
    if source_width == 0 || source_height == 0 || width == 0 || height == 0 {
        return Vec::new();
    }
    let source_aspect = source_width as f64 / source_height as f64;
    let target_aspect = width as f64 / height as f64;
    let (crop_x, crop_y, crop_width, crop_height) = if source_aspect > target_aspect {
        let crop_width = (source_height as f64 * target_aspect).round() as u32;
        (
            (source_width - crop_width) / 2,
            0,
            crop_width,
            source_height,
        )
    } else {
        let crop_height = (source_width as f64 / target_aspect).round() as u32;
        (
            0,
            (source_height - crop_height) / 2,
            source_width,
            crop_height,
        )
    };
    let mut output = vec![0u8; width as usize * height as usize * 4];
    for y in 0..height {
        let source_y = crop_y + (y as u64 * crop_height as u64 / height as u64) as u32;
        for x in 0..width {
            let output_x = if mirror { width - 1 - x } else { x };
            let source_x = crop_x + (x as u64 * crop_width as u64 / width as u64) as u32;
            let source_offset = ((source_y * source_width + source_x) * 4) as usize;
            let output_offset = ((y * width + output_x) * 4) as usize;
            output[output_offset..output_offset + 4]
                .copy_from_slice(&source[source_offset..source_offset + 4]);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_resize_crops_and_mirrors_bgra() {
        let source = [1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255];
        let output = scale_aspect_fill(&source, 4, 1, 2, 1, true);
        assert_eq!(&output[0..4], &[3, 0, 0, 255]);
        assert_eq!(&output[4..8], &[2, 0, 0, 255]);
    }
}
