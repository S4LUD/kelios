//! Non-blocking virtual-background pipeline for camera preview frames.

use std::io::Cursor;
use std::path::Path;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{Context, Result};
use image::ImageReader;
use tracing::{info, warn};
use tract_onnx::prelude::*;

use crate::{CamFrame, CamSlot};

const MODEL_WIDTH: usize = 256;
const MODEL_HEIGHT: usize = 256;
const MODEL_BYTES: &[u8] = include_bytes!("../models/mediapipe-selfie.onnx");

#[derive(Clone)]
pub struct BackgroundImage {
    pixels: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Default)]
pub enum BackgroundEffect {
    #[default]
    None,
    Blur,
    Color([u8; 3]),
    Image(BackgroundImage),
}

pub type BackgroundSettings = Arc<RwLock<BackgroundEffect>>;

#[derive(Clone)]
struct PersonMask {
    alpha: Arc<[f32]>,
    sequence: u64,
}

pub fn load_background_image(path: impl AsRef<Path>) -> Result<BackgroundImage> {
    let metadata = std::fs::metadata(path.as_ref())
        .with_context(|| format!("could not inspect {}", path.as_ref().display()))?;
    if metadata.len() > 50 * 1024 * 1024 {
        anyhow::bail!("background image exceeds the 50 MB limit");
    }
    let mut reader = ImageReader::open(path.as_ref())
        .with_context(|| format!("could not open {}", path.as_ref().display()))?
        .with_guessed_format()
        .context("could not identify the image format")?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .context("could not decode the background image")?
        .to_rgba8();
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        anyhow::bail!("background image is empty");
    }
    let mut pixels = decoded.into_raw();
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Ok(BackgroundImage {
        pixels: pixels.into(),
        width,
        height,
    })
}

/// Starts independent mask and compositor workers. A slow inference pass can
/// lower mask cadence, but can never stall camera capture.
pub fn spawn_background_pipeline(
    raw: CamSlot,
    output: CamSlot,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
) -> Result<Vec<JoinHandle<()>>> {
    let masks = Arc::new(Mutex::new(None::<PersonMask>));
    let infer_raw = raw.clone();
    let infer_settings = settings.clone();
    let infer_stop = stop.clone();
    let infer_masks = masks.clone();
    let inference = std::thread::Builder::new()
        .name("kelios-cam-mask".into())
        .spawn(move || run_inference(infer_raw, infer_masks, infer_settings, infer_stop))
        .context("could not start camera segmentation worker")?;
    let compositor = std::thread::Builder::new()
        .name("kelios-cam-compose".into())
        .spawn(move || run_compositor(raw, output, masks, settings, stop))
        .context("could not start camera compositor worker")?;
    Ok(vec![inference, compositor])
}

fn build_model() -> TractResult<Arc<TypedRunnableModel>> {
    let mut reader = Cursor::new(MODEL_BYTES);
    tract_onnx::onnx()
        .model_for_read(&mut reader)?
        .with_input_fact(0, f32::fact([1, 3, MODEL_HEIGHT, MODEL_WIDTH]).into())?
        .with_output_fact(0, f32::fact([1, 1, MODEL_HEIGHT, MODEL_WIDTH]).into())?
        .into_optimized()?
        .into_runnable()
}

fn run_inference(
    raw: CamSlot,
    masks: Arc<Mutex<Option<PersonMask>>>,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
) {
    let mut model = None;
    let mut last_sequence = 0u64;
    let mut previous = Vec::<f32>::new();
    while !stop.load(Ordering::Acquire) {
        if matches!(*settings.read().unwrap(), BackgroundEffect::None) {
            std::thread::sleep(Duration::from_millis(40));
            continue;
        }
        if model.is_none() {
            match build_model() {
                Ok(loaded) => {
                    info!("camera background segmentation model ready");
                    model = Some(loaded);
                }
                Err(err) => {
                    warn!("camera background model unavailable: {err:#}");
                    return;
                }
            }
        }
        let frame = raw.lock().unwrap().clone();
        let Some(frame) = frame.filter(|frame| frame.sequence != last_sequence) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        last_sequence = frame.sequence;
        let input = preprocess(&frame);
        let tensor = match Tensor::from_shape(&[1, 3, MODEL_HEIGHT, MODEL_WIDTH], &input) {
            Ok(tensor) => tensor,
            Err(err) => {
                warn!("camera mask input failed: {err:#}");
                return;
            }
        };
        let result = model.as_ref().unwrap().run(tvec!(tensor.into()));
        let Ok(outputs) = result else {
            warn!(
                "camera background inference failed: {:#}",
                result.unwrap_err()
            );
            return;
        };
        let Ok(view) = outputs[0].to_plain_array_view::<f32>() else {
            warn!("camera background model returned an invalid mask");
            return;
        };
        let current = view.iter().copied();
        if previous.len() != MODEL_WIDTH * MODEL_HEIGHT {
            previous = current.map(clean_alpha).collect();
        } else {
            for (old, new) in previous.iter_mut().zip(current) {
                *old = *old * 0.35 + clean_alpha(new) * 0.65;
            }
        }
        *masks.lock().unwrap() = Some(PersonMask {
            alpha: previous.clone().into(),
            sequence: frame.sequence,
        });
    }
}

fn clean_alpha(value: f32) -> f32 {
    let x = ((value - 0.08) / 0.84).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn preprocess(frame: &CamFrame) -> Vec<f32> {
    let mut input = vec![0.0; 3 * MODEL_WIDTH * MODEL_HEIGHT];
    let sw = frame.width as usize;
    let sh = frame.height as usize;
    for y in 0..MODEL_HEIGHT {
        let sy = (y * sh / MODEL_HEIGHT).min(sh - 1);
        for x in 0..MODEL_WIDTH {
            let sx = (x * sw / MODEL_WIDTH).min(sw - 1);
            let source = (sy * sw + sx) * 4;
            let target = y * MODEL_WIDTH + x;
            input[target] = frame.data[source + 2] as f32 / 255.0;
            input[MODEL_WIDTH * MODEL_HEIGHT + target] = frame.data[source + 1] as f32 / 255.0;
            input[2 * MODEL_WIDTH * MODEL_HEIGHT + target] = frame.data[source] as f32 / 255.0;
        }
    }
    input
}

fn run_compositor(
    raw: CamSlot,
    output: CamSlot,
    masks: Arc<Mutex<Option<PersonMask>>>,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
) {
    let mut last_sequence = 0u64;
    let mut cached_image_key = (0usize, 0u32, 0u32);
    let mut cached_image = Vec::new();
    while !stop.load(Ordering::Acquire) {
        let frame = raw.lock().unwrap().clone();
        let Some(frame) = frame.filter(|frame| frame.sequence != last_sequence) else {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        last_sequence = frame.sequence;
        let effect = settings.read().unwrap().clone();
        if matches!(effect, BackgroundEffect::None) {
            *output.lock().unwrap() = Some(frame);
            continue;
        }
        let mask = masks.lock().unwrap().clone();
        let Some(mask) = mask.filter(|mask| frame.sequence.saturating_sub(mask.sequence) <= 30)
        else {
            *output.lock().unwrap() = Some(frame);
            continue;
        };
        let background = match effect {
            BackgroundEffect::None => unreachable!(),
            BackgroundEffect::Blur => box_blur(&frame.data, frame.width, frame.height, 9),
            BackgroundEffect::Color(rgb) => {
                let mut pixels = vec![0u8; frame.data.len()];
                for px in pixels.as_chunks_mut::<4>().0 {
                    px.copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
                }
                pixels
            }
            BackgroundEffect::Image(image) => {
                let key = (
                    Arc::as_ptr(&image.pixels) as *const u8 as usize,
                    frame.width,
                    frame.height,
                );
                if key != cached_image_key {
                    cached_image = scale_cover(&image, frame.width, frame.height);
                    cached_image_key = key;
                }
                cached_image.clone()
            }
        };
        let pixels = composite(&frame, &background, &mask.alpha);
        *output.lock().unwrap() = Some(CamFrame {
            data: pixels.into(),
            width: frame.width,
            height: frame.height,
            sequence: frame.sequence,
        });
    }
}

fn composite(frame: &CamFrame, background: &[u8], mask: &[f32]) -> Vec<u8> {
    let (w, h) = (frame.width as usize, frame.height as usize);
    let mut out = vec![0u8; frame.data.len()];
    for y in 0..h {
        let gy = (y as f32 + 0.5) * MODEL_HEIGHT as f32 / h as f32 - 0.5;
        let my0 = gy.floor().max(0.0) as usize;
        let my1 = (my0 + 1).min(MODEL_HEIGHT - 1);
        let fy = (gy - my0 as f32).clamp(0.0, 1.0);
        for x in 0..w {
            let gx = (x as f32 + 0.5) * MODEL_WIDTH as f32 / w as f32 - 0.5;
            let mx0 = gx.floor().max(0.0) as usize;
            let mx1 = (mx0 + 1).min(MODEL_WIDTH - 1);
            let fx = (gx - mx0 as f32).clamp(0.0, 1.0);
            let top =
                mask[my0 * MODEL_WIDTH + mx0] * (1.0 - fx) + mask[my0 * MODEL_WIDTH + mx1] * fx;
            let bottom =
                mask[my1 * MODEL_WIDTH + mx0] * (1.0 - fx) + mask[my1 * MODEL_WIDTH + mx1] * fx;
            let alpha = top * (1.0 - fy) + bottom * fy;
            let inv = 1.0 - alpha;
            let offset = (y * w + x) * 4;
            for c in 0..3 {
                out[offset + c] = (frame.data[offset + c] as f32 * alpha
                    + background[offset + c] as f32 * inv)
                    .round() as u8;
            }
            out[offset + 3] = 255;
        }
    }
    out
}

fn box_blur(source: &[u8], width: u32, height: u32, radius: usize) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut horizontal = vec![0u8; source.len()];
    let mut output = vec![0u8; source.len()];
    for y in 0..h {
        let mut sums = [0u32; 3];
        for x in 0..w {
            let add = (x + radius).min(w - 1);
            if x == 0 {
                for xx in 0..=add {
                    for c in 0..3 {
                        sums[c] += source[(y * w + xx) * 4 + c] as u32;
                    }
                }
            } else {
                let previous_add = (x - 1 + radius).min(w - 1);
                if add > previous_add {
                    for c in 0..3 {
                        sums[c] += source[(y * w + add) * 4 + c] as u32;
                    }
                }
                if x > radius {
                    let remove = x - radius - 1;
                    for c in 0..3 {
                        sums[c] -= source[(y * w + remove) * 4 + c] as u32;
                    }
                }
            }
            let count = ((x + radius).min(w - 1) - x.saturating_sub(radius) + 1) as u32;
            for c in 0..3 {
                horizontal[(y * w + x) * 4 + c] = (sums[c] / count) as u8;
            }
            horizontal[(y * w + x) * 4 + 3] = 255;
        }
    }
    for x in 0..w {
        let mut sums = [0u32; 3];
        for y in 0..h {
            let add = (y + radius).min(h - 1);
            if y == 0 {
                for yy in 0..=add {
                    for c in 0..3 {
                        sums[c] += horizontal[(yy * w + x) * 4 + c] as u32;
                    }
                }
            } else {
                let previous_add = (y - 1 + radius).min(h - 1);
                if add > previous_add {
                    for c in 0..3 {
                        sums[c] += horizontal[(add * w + x) * 4 + c] as u32;
                    }
                }
                if y > radius {
                    let remove = y - radius - 1;
                    for c in 0..3 {
                        sums[c] -= horizontal[(remove * w + x) * 4 + c] as u32;
                    }
                }
            }
            let count = ((y + radius).min(h - 1) - y.saturating_sub(radius) + 1) as u32;
            for c in 0..3 {
                output[(y * w + x) * 4 + c] = (sums[c] / count) as u8;
            }
            output[(y * w + x) * 4 + 3] = 255;
        }
    }
    output
}

fn scale_cover(image: &BackgroundImage, dst_w: u32, dst_h: u32) -> Vec<u8> {
    let scale = (dst_w as f32 / image.width as f32).max(dst_h as f32 / image.height as f32);
    let visible_w = dst_w as f32 / scale;
    let visible_h = dst_h as f32 / scale;
    let x0 = (image.width as f32 - visible_w) * 0.5;
    let y0 = (image.height as f32 - visible_h) * 0.5;
    let mut output = vec![0u8; dst_w as usize * dst_h as usize * 4];
    for y in 0..dst_h as usize {
        let sy = (y0 + y as f32 / scale)
            .floor()
            .clamp(0.0, image.height as f32 - 1.0) as usize;
        for x in 0..dst_w as usize {
            let sx = (x0 + x as f32 / scale)
                .floor()
                .clamp(0.0, image.width as f32 - 1.0) as usize;
            let src = (sy * image.width as usize + sx) * 4;
            let dst = (y * dst_w as usize + x) * 4;
            output[dst..dst + 4].copy_from_slice(&image.pixels[src..src + 4]);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_cleanup_clamps_and_smooths() {
        assert_eq!(clean_alpha(-1.0), 0.0);
        assert_eq!(clean_alpha(2.0), 1.0);
        assert!((clean_alpha(0.5) - 0.5).abs() < 0.001);
    }

    #[test]
    fn composite_obeys_mask_extremes() {
        let frame = CamFrame {
            data: vec![10, 20, 30, 255].into(),
            width: 1,
            height: 1,
            sequence: 1,
        };
        let background = [100, 110, 120, 255];
        let mut mask = vec![0.0; MODEL_WIDTH * MODEL_HEIGHT];
        assert_eq!(
            &composite(&frame, &background, &mask)[..3],
            &background[..3]
        );
        mask.fill(1.0);
        assert_eq!(
            &composite(&frame, &background, &mask)[..3],
            &frame.data[..3]
        );
    }

    #[test]
    fn blur_preserves_constant_pixels() {
        let pixels = [20, 40, 80, 255].repeat(25);
        assert_eq!(box_blur(&pixels, 5, 5, 2), pixels);
    }
}
