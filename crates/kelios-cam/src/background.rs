//! Non-blocking virtual-background pipeline for camera preview frames.

use std::io::Cursor;
use std::path::Path;
use std::sync::{
    Arc, Mutex, OnceLock, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::ImageReader;
use tracing::{info, warn};
use tract_onnx::prelude::*;

use crate::{CamFrame, CamSlot};

const MODEL_WIDTH: usize = 256;
const MODEL_HEIGHT: usize = 256;
// Mask reuse is measured in elapsed time, never camera-frame count. Fast
// cameras must not freeze just because they produce more than eight frames.
const MASK_STALL_TIMEOUT: Duration = Duration::from_secs(1);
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

#[derive(Clone, Default)]
pub struct CameraEffects {
    pub background: BackgroundEffect,
    pub mirror: bool,
}

pub type BackgroundSettings = Arc<RwLock<CameraEffects>>;

#[derive(Clone)]
struct PersonMask {
    alpha: Arc<[u8]>,
    // Keep the actual source, not just its sequence. When inference falls
    // behind we can present a matched frame/mask instead of exposing raw video
    // or applying an old silhouette to a newer camera pose.
    frame: CamFrame,
    updated_at: Instant,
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

fn shared_model() -> TractResult<Arc<TypedRunnableModel>> {
    static MODEL: OnceLock<Arc<TypedRunnableModel>> = OnceLock::new();
    if let Some(model) = MODEL.get() {
        return Ok(model.clone());
    }
    let model = build_model()?;
    Ok(MODEL.get_or_init(|| model).clone())
}

fn run_inference(
    raw: CamSlot,
    masks: Arc<Mutex<Option<PersonMask>>>,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
) {
    // Model construction is intentionally performed on this background
    // worker as soon as the camera starts. Selecting Blur/Color/Image later
    // can then take effect on the next frame instead of paying a cold-start
    // compilation delay after the user's click.
    let model = match shared_model() {
        Ok(loaded) => {
            info!("camera background segmentation model ready");
            Some(loaded)
        }
        Err(err) => {
            warn!("camera background model unavailable: {err:#}");
            None
        }
    };
    let mut last_sequence = 0u64;
    let mut previous = Vec::<f32>::new();
    while !stop.load(Ordering::Acquire) {
        if matches!(settings.read().unwrap().background, BackgroundEffect::None) {
            masks.lock().unwrap().take();
            previous.clear();
            last_sequence = 0;
            std::thread::sleep(Duration::from_millis(40));
            continue;
        }
        let Some(model) = model.as_ref() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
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
        let result = model.run(tvec!(tensor.into()));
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
        if view.len() != MODEL_WIDTH * MODEL_HEIGHT || view.iter().any(|v| !v.is_finite()) {
            warn!("camera background model returned an invalid mask size or value");
            continue;
        }
        let current = view.iter().copied();
        if previous.len() != MODEL_WIDTH * MODEL_HEIGHT {
            previous = current.map(clean_alpha).collect();
        } else {
            for (old, new) in previous.iter_mut().zip(current) {
                *old = *old * 0.35 + clean_alpha(new) * 0.65;
            }
        }
        *masks.lock().unwrap() = Some(PersonMask {
            alpha: resize_mask(&previous, frame.width, frame.height).into(),
            frame,
            updated_at: Instant::now(),
        });
    }
}

fn clean_alpha(value: f32) -> f32 {
    let x = ((value - 0.08) / 0.84).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Upscale a segmentation result once per inference result. The compositor
/// can then blend every camera frame with cheap integer arithmetic instead of
/// repeating bilinear mask sampling for every output pixel and video frame.
fn resize_mask(mask: &[f32], width: u32, height: u32) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut output = vec![0u8; width.saturating_mul(height)];
    if width == 0 || height == 0 || mask.len() != MODEL_WIDTH * MODEL_HEIGHT {
        return output;
    }
    for y in 0..height {
        let gy = (y as f32 + 0.5) * MODEL_HEIGHT as f32 / height as f32 - 0.5;
        let y0 = gy.floor().max(0.0) as usize;
        let y1 = (y0 + 1).min(MODEL_HEIGHT - 1);
        let fy = (gy - y0 as f32).clamp(0.0, 1.0);
        for x in 0..width {
            let gx = (x as f32 + 0.5) * MODEL_WIDTH as f32 / width as f32 - 0.5;
            let x0 = gx.floor().max(0.0) as usize;
            let x1 = (x0 + 1).min(MODEL_WIDTH - 1);
            let fx = (gx - x0 as f32).clamp(0.0, 1.0);
            let top = mask[y0 * MODEL_WIDTH + x0] * (1.0 - fx) + mask[y0 * MODEL_WIDTH + x1] * fx;
            let bottom =
                mask[y1 * MODEL_WIDTH + x0] * (1.0 - fx) + mask[y1 * MODEL_WIDTH + x1] * fx;
            output[y * width + x] = ((top * (1.0 - fy) + bottom * fy) * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
    output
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
    let mut compositor = BackgroundCompositor::default();
    while !stop.load(Ordering::Acquire) {
        let frame = raw.lock().unwrap().clone();
        let Some(frame) = frame else {
            std::thread::sleep(Duration::from_millis(4));
            continue;
        };
        let effects = settings.read().unwrap().clone();
        let mask = masks.lock().unwrap().clone();
        if let Some(composed) = compositor.render(&frame, mask.as_ref(), &effects) {
            *output.lock().unwrap() = Some(composed);
        } else {
            std::thread::sleep(Duration::from_millis(4));
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EffectKey {
    None,
    Blur,
    Color([u8; 3]),
    Image(usize, u32, u32),
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct RenderKey {
    source: Option<u64>,
    mask: Option<u64>,
    width: u32,
    height: u32,
    effect: EffectKey,
    mirror: bool,
}
#[derive(Default)]
struct BackgroundCompositor {
    last: Option<RenderKey>,
    last_good: Option<(CamFrame, PersonMask)>,
    sequence: u64,
    cached_image_key: (usize, u32, u32),
    cached_image: Vec<u8>,
}
impl BackgroundCompositor {
    fn render(
        &mut self,
        raw: &CamFrame,
        mask: Option<&PersonMask>,
        effects: &CameraEffects,
    ) -> Option<CamFrame> {
        self.render_at(raw, mask, effects, Instant::now())
    }
    fn render_at(
        &mut self,
        raw: &CamFrame,
        mask: Option<&PersonMask>,
        effects: &CameraEffects,
        now: Instant,
    ) -> Option<CamFrame> {
        let bytes = (raw.width as usize)
            .checked_mul(raw.height as usize)?
            .checked_mul(4)?;
        if raw.width == 0 || raw.height == 0 || raw.data.len() != bytes {
            return None;
        }
        let effect = match &effects.background {
            BackgroundEffect::None => EffectKey::None,
            BackgroundEffect::Blur => EffectKey::Blur,
            BackgroundEffect::Color(rgb) => EffectKey::Color(*rgb),
            BackgroundEffect::Image(image) => EffectKey::Image(
                Arc::as_ptr(&image.pixels) as *const u8 as usize,
                image.width,
                image.height,
            ),
        };
        let mask = mask.filter(|m| {
            m.frame.width == raw.width
                && m.frame.height == raw.height
                && m.frame.data.len() == bytes
                && m.alpha.len() == bytes / 4
                && now
                    .checked_duration_since(m.updated_at)
                    .is_some_and(|age| age <= MASK_STALL_TIMEOUT)
        });
        let (source, mask) = if matches!(effect, EffectKey::None) {
            self.last_good = None;
            (Some(raw), None)
        } else {
            // Composite the latest camera pixels at capture cadence, reusing a
            // recent mask between independent inference updates. Only a real
            // stall retains the last displayed source/mask, avoiding both a
            // raw-room flash and a jump back to the inference input frame.
            if let Some(mask) = mask {
                self.last_good = Some((raw.clone(), mask.clone()));
            }
            match self
                .last_good
                .as_ref()
                .filter(|(frame, _)| frame.width == raw.width && frame.height == raw.height)
            {
                Some((frame, mask)) => (Some(frame), Some(mask)),
                None => (None, None),
            }
        };
        let key = RenderKey {
            source: source.map(|f| f.sequence),
            mask: mask.map(|m| m.frame.sequence),
            width: raw.width,
            height: raw.height,
            effect,
            mirror: effects.mirror,
        };
        if self.last == Some(key) {
            return None;
        }
        if !matches!(effect, EffectKey::Image(..)) {
            self.cached_image_key = (0, 0, 0);
            self.cached_image.clear();
        }
        if matches!(effect, EffectKey::None) {
            let mut frame = if effects.mirror {
                mirrored_frame(raw)
            } else {
                raw.clone()
            };
            self.last = Some(key);
            self.sequence = self.sequence.saturating_add(1);
            frame.sequence = self.sequence;
            return Some(frame);
        }
        // Before the first mask (or after a dimension change), show an opaque
        // safe placeholder. Never reuse the previous raw output while waiting.
        let mut pixels = match &effects.background {
            BackgroundEffect::Blur if source.is_none() => [24, 25, 29, 255].repeat(bytes / 4),
            BackgroundEffect::None => unreachable!(),
            BackgroundEffect::Blur => {
                let frame = source.unwrap();
                let background = box_blur(&frame.data, frame.width, frame.height, 9);
                composite(frame, &background, &mask.unwrap().alpha)
            }
            BackgroundEffect::Color(rgb) => match source {
                Some(frame) => composite_color(frame, *rgb, &mask.unwrap().alpha),
                None => [rgb[2], rgb[1], rgb[0], 255].repeat(bytes / 4),
            },
            BackgroundEffect::Image(image) => {
                let key = (
                    Arc::as_ptr(&image.pixels) as *const u8 as usize,
                    raw.width,
                    raw.height,
                );
                if key != self.cached_image_key {
                    self.cached_image = scale_cover(image, raw.width, raw.height);
                    self.cached_image_key = key;
                }
                match source {
                    Some(frame) => composite(frame, &self.cached_image, &mask.unwrap().alpha),
                    None => self.cached_image.clone(),
                }
            }
        };
        if effects.mirror {
            mirror_bgra_in_place(&mut pixels, raw.width, raw.height);
        }
        self.last = Some(key);
        // Publication identity is independent of capture identity: effect and
        // mirror changes must reach consumers even if the camera is paused.
        self.sequence = self.sequence.saturating_add(1);
        Some(CamFrame {
            data: pixels.into(),
            width: raw.width,
            height: raw.height,
            sequence: self.sequence,
        })
    }
}

fn mirrored_frame(frame: &CamFrame) -> CamFrame {
    let mut pixels = frame.data.to_vec();
    mirror_bgra_in_place(&mut pixels, frame.width, frame.height);
    CamFrame {
        data: pixels.into(),
        width: frame.width,
        height: frame.height,
        sequence: frame.sequence,
    }
}

fn mirror_bgra_in_place(pixels: &mut [u8], width: u32, height: u32) {
    let (width, height) = (width as usize, height as usize);
    if pixels.len() != width.saturating_mul(height).saturating_mul(4) {
        return;
    }
    for row in pixels.chunks_exact_mut(width * 4) {
        for x in 0..(width / 2) {
            let opposite = width - 1 - x;
            for channel in 0..4 {
                row.swap(x * 4 + channel, opposite * 4 + channel);
            }
        }
    }
}

fn composite(frame: &CamFrame, background: &[u8], mask: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; frame.data.len()];
    for (index, alpha) in mask.iter().copied().enumerate() {
        let inverse = 255u16 - u16::from(alpha);
        let alpha = u16::from(alpha);
        let offset = index * 4;
        for channel in 0..3 {
            out[offset + channel] = ((u16::from(frame.data[offset + channel]) * alpha
                + u16::from(background[offset + channel]) * inverse
                + 127)
                / 255) as u8;
        }
        out[offset + 3] = 255;
    }
    out
}

fn composite_color(frame: &CamFrame, rgb: [u8; 3], mask: &[u8]) -> Vec<u8> {
    let background = [rgb[2], rgb[1], rgb[0]];
    let mut out = vec![0u8; frame.data.len()];
    for (index, alpha) in mask.iter().copied().enumerate() {
        let inverse = 255u16 - u16::from(alpha);
        let alpha = u16::from(alpha);
        let offset = index * 4;
        for channel in 0..3 {
            out[offset + channel] = ((u16::from(frame.data[offset + channel]) * alpha
                + u16::from(background[channel]) * inverse
                + 127)
                / 255) as u8;
        }
        out[offset + 3] = 255;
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
    fn source(sequence: u64, bright: u8) -> CamFrame {
        CamFrame {
            data: vec![bright, 20, 30, 255, 40, 50, bright, 255].into(),
            width: 2,
            height: 1,
            sequence,
        }
    }
    fn effects() -> Vec<BackgroundEffect> {
        vec![
            BackgroundEffect::Blur,
            BackgroundEffect::Color([70, 80, 90]),
            BackgroundEffect::Image(BackgroundImage {
                pixels: vec![100, 110, 120, 255].into(),
                width: 1,
                height: 1,
            }),
        ]
    }
    #[test]
    fn all_effects_update_at_camera_cadence_between_mask_updates() {
        for effect in effects() {
            let now = Instant::now();
            let mut compositor = BackgroundCompositor::default();
            let frame = source(1, 100);
            let mask = PersonMask {
                frame: frame.clone(),
                alpha: vec![0, 255].into(),
                updated_at: now,
            };
            let settings = CameraEffects {
                background: effect,
                mirror: false,
            };
            let first = compositor
                .render_at(&frame, Some(&mask), &settings, now)
                .unwrap();
            let mut previous = first.sequence;
            // Simulate a fast camera far beyond the old eight-frame cutoff,
            // while the inference worker has not finished its next mask.
            for sequence in 2..100 {
                let raw = source(sequence, 200);
                let output = compositor
                    .render_at(
                        &raw,
                        Some(&mask),
                        &settings,
                        now + Duration::from_millis(sequence * 3),
                    )
                    .unwrap();
                assert_eq!(output.data[6], raw.data[6]);
                assert_ne!(output.data[0], raw.data[0]);
                assert!(output.sequence > previous);
                previous = output.sequence;
            }
            let next_mask = PersonMask {
                frame: source(90, 150),
                alpha: vec![0, 255].into(),
                updated_at: now + Duration::from_millis(350),
            };
            let next = compositor
                .render_at(
                    &source(110, 200),
                    Some(&next_mask),
                    &settings,
                    now + Duration::from_millis(400),
                )
                .unwrap();
            assert_eq!(next.data[6], 200);
            assert!(next.sequence > first.sequence);
            assert_eq!(
                compositor
                    .render_at(
                        &source(200, 250),
                        Some(&next_mask),
                        &settings,
                        now + Duration::from_millis(450)
                    )
                    .unwrap()
                    .data[6],
                250
            );
        }
    }
    #[test]
    fn prolonged_stalls_hold_last_displayed_frame_and_recover_without_raw_flashes() {
        for effect in effects() {
            let now = Instant::now();
            let raw = source(1, 100);
            let mask = PersonMask {
                frame: raw.clone(),
                alpha: vec![0, 255].into(),
                updated_at: now,
            };
            let mut compositor = BackgroundCompositor::default();
            let mut settings = CameraEffects {
                background: effect,
                mirror: false,
            };
            compositor
                .render_at(&raw, Some(&mask), &settings, now)
                .unwrap();
            let last = compositor
                .render_at(
                    &source(2, 200),
                    Some(&mask),
                    &settings,
                    now + Duration::from_millis(900),
                )
                .unwrap();
            assert!(
                compositor
                    .render_at(
                        &source(3, 250),
                        Some(&mask),
                        &settings,
                        now + Duration::from_millis(1100)
                    )
                    .is_none()
            );
            settings.mirror = true;
            let held = compositor
                .render_at(
                    &source(4, 250),
                    None,
                    &settings,
                    now + Duration::from_millis(1200),
                )
                .unwrap();
            assert_eq!(&held.data[..4], &last.data[4..8]);
            let recovered = PersonMask {
                frame: source(4, 150),
                alpha: vec![0, 255].into(),
                updated_at: now + Duration::from_millis(1300),
            };
            settings.mirror = false;
            let live = compositor
                .render_at(
                    &source(5, 220),
                    Some(&recovered),
                    &settings,
                    now + Duration::from_millis(1350),
                )
                .unwrap();
            assert_eq!(live.data[6], 220);
            assert!(live.sequence > held.sequence);
        }
    }
    #[test]
    fn missing_and_invalid_masks_never_publish_raw_video_for_any_effect() {
        let raw = source(1, 180);
        for effect in effects() {
            let mut compositor = BackgroundCompositor::default();
            let settings = CameraEffects {
                background: effect,
                mirror: false,
            };
            let waiting = compositor.render(&raw, None, &settings).unwrap();
            assert_ne!(&*waiting.data, &*raw.data);
            let invalid = PersonMask {
                frame: raw.clone(),
                alpha: vec![255].into(),
                updated_at: Instant::now(),
            };
            assert!(compositor.render(&raw, Some(&invalid), &settings).is_none());
            let valid = PersonMask {
                frame: raw.clone(),
                alpha: vec![255; 2].into(),
                updated_at: Instant::now(),
            };
            let ready = compositor.render(&raw, Some(&valid), &settings).unwrap();
            assert_eq!(&*ready.data, &*raw.data);
            let resized = CamFrame {
                data: vec![200, 201, 202, 255].into(),
                width: 1,
                height: 1,
                sequence: 2,
            };
            let waiting = compositor
                .render(&resized, Some(&valid), &settings)
                .unwrap();
            assert_ne!(&*waiting.data, &*resized.data);
        }
    }
    #[test]
    fn paused_capture_still_updates_effects_mirror_and_explicit_off_with_new_identity() {
        let raw = source(5, 150);
        let mask = PersonMask {
            frame: raw.clone(),
            alpha: vec![255, 0].into(),
            updated_at: Instant::now(),
        };
        let mut compositor = BackgroundCompositor::default();
        let mut settings = CameraEffects {
            background: BackgroundEffect::Color([1, 2, 3]),
            mirror: false,
        };
        let first = compositor.render(&raw, Some(&mask), &settings).unwrap();
        settings.background = BackgroundEffect::Color([4, 5, 6]);
        let changed = compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert_ne!(&*first.data, &*changed.data);
        assert!(changed.sequence > first.sequence);
        settings.mirror = true;
        let mirrored = compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert_eq!(&mirrored.data[..4], &changed.data[4..8]);
        settings.background = BackgroundEffect::None;
        settings.mirror = false;
        let off = compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert_eq!(&*off.data, &*raw.data);
        assert!(off.sequence > mirrored.sequence);
    }
    #[test]
    fn changing_image_after_another_effect_invalidates_the_scaled_image_cache() {
        let raw = source(1, 180);
        let mask = PersonMask {
            frame: raw.clone(),
            alpha: vec![0; 2].into(),
            updated_at: Instant::now(),
        };
        let mut compositor = BackgroundCompositor::default();
        let mut settings = CameraEffects {
            background: effects().pop().unwrap(),
            mirror: false,
        };
        let first = compositor.render(&raw, Some(&mask), &settings).unwrap();
        settings.background = BackgroundEffect::Blur;
        compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert!(compositor.cached_image.is_empty());
        settings.background = BackgroundEffect::Image(BackgroundImage {
            pixels: vec![10, 11, 12, 255].into(),
            width: 1,
            height: 1,
        });
        let next = compositor.render(&raw, Some(&mask), &settings).unwrap();
        assert_ne!(&*first.data, &*next.data);
        assert_eq!(&next.data[..4], &[10, 11, 12, 255]);
    }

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
        let mut mask = vec![0u8; 1];
        assert_eq!(
            &composite(&frame, &background, &mask)[..3],
            &background[..3]
        );
        mask.fill(255);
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

    #[test]
    fn mirror_reverses_each_row_without_changing_channels() {
        let mut pixels = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        mirror_bgra_in_place(&mut pixels, 2, 2);
        assert_eq!(
            pixels,
            vec![5, 6, 7, 8, 1, 2, 3, 4, 13, 14, 15, 16, 9, 10, 11, 12]
        );
    }
}
