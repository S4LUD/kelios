//! Non-blocking virtual-background pipeline for camera preview frames.

use std::io::Cursor;
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex, OnceLock, RwLock,
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::ImageReader;
use tracing::{debug, info, warn};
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
    alpha: Arc<Vec<u8>>,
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
    let mut runtime = match shared_model().and_then(|model| model.spawn()) {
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
    let mut stabilizer = MaskStabilizer::default();
    let mut input = vec![0.0; 3 * MODEL_WIDTH * MODEL_HEIGHT];
    let mut resizer = MaskResizer::default();
    let mut recycle = Vec::<Arc<Vec<u8>>>::with_capacity(2);
    let mut smoothed_at = None::<Instant>;
    let mut last_report = Instant::now();
    while !stop.load(Ordering::Acquire) {
        if matches!(settings.read().unwrap().background, BackgroundEffect::None) {
            masks.lock().unwrap().take();
            stabilizer.clear();
            smoothed_at = None;
            last_sequence = 0;
            std::thread::sleep(Duration::from_millis(40));
            continue;
        }
        let Some(runtime) = runtime.as_mut() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let frame = raw.lock().unwrap().clone();
        let Some(frame) = frame.filter(|frame| frame.sequence != last_sequence) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        last_sequence = frame.sequence;
        let started = Instant::now();
        if !preprocess_into(&frame, &mut input) {
            warn!("camera mask input has invalid dimensions or pixels");
            continue;
        }
        let prepared = Instant::now();
        let tensor = match Tensor::from_shape(&[1, 3, MODEL_HEIGHT, MODEL_WIDTH], &input) {
            Ok(tensor) => tensor,
            Err(err) => {
                warn!("camera mask input failed: {err:#}");
                return;
            }
        };
        // Each camera owns one execution state. Reuse its operator/scratch
        // storage instead of spawning a fresh Tract state for every frame.
        let result = runtime.run(tvec!(tensor.into()));
        let inferred = Instant::now();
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
        if resizer.dimensions != (frame.width, frame.height) {
            stabilizer.clear();
            smoothed_at = None;
        }
        let now = Instant::now();
        stabilizer.update(
            view.iter().copied(),
            &input,
            smoothed_at.map_or(Duration::ZERO, |at| now.saturating_duration_since(at)),
        );
        smoothed_at = Some(now);
        // Reclaim only buffers no consumer still references. Old published
        // masks remain immutable; at most two spare buffers are retained.
        let reusable = recycle
            .iter()
            .position(|alpha| Arc::strong_count(alpha) == 1);
        let mut alpha = reusable
            .and_then(|index| Arc::try_unwrap(recycle.swap_remove(index)).ok())
            .unwrap_or_default();
        resizer.resize_into(&stabilizer.alpha, frame.width, frame.height, &mut alpha);
        let finished = Instant::now();
        let old = masks.lock().unwrap().replace(PersonMask {
            alpha: Arc::new(alpha),
            frame,
            updated_at: finished,
        });
        if let Some(old) = old {
            if recycle.len() < 2 {
                recycle.push(old.alpha);
            }
        }
        if finished.duration_since(last_report) >= Duration::from_secs(5) {
            debug!(
                preprocess_ms = prepared.duration_since(started).as_secs_f64() * 1000.,
                inference_ms = inferred.duration_since(prepared).as_secs_f64() * 1000.,
                mask_ms = finished.duration_since(inferred).as_secs_f64() * 1000.,
                total_ms = finished.duration_since(started).as_secs_f64() * 1000.,
                "camera segmentation timing"
            );
            last_report = finished;
        }
    }
}

fn clean_alpha(value: f32) -> f32 {
    let x = ((value - 0.08) / 0.84).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Mask changes alone are not motion: uncertain hair can switch classes even
/// in a stationary image. Measure local RGB changes in the inference input,
/// retaining uncertain foreground briefly only where the source stays still.
/// All buffers are model-sized and reused; capture/compositing never wait here.
#[derive(Default)]
struct MaskStabilizer {
    alpha: Vec<f32>,
    previous_rgb: Vec<f32>,
    change: Vec<f32>,
    loss_age: Vec<f32>,
}

impl MaskStabilizer {
    fn clear(&mut self) {
        self.alpha.clear();
        self.previous_rgb.clear();
        self.loss_age.clear();
    }

    fn update(
        &mut self,
        current: impl ExactSizeIterator<Item = f32>,
        rgb: &[f32],
        elapsed: Duration,
    ) {
        let count = current.len();
        // Long gaps and geometry/effect resets must not inherit an old pose.
        if self.alpha.len() != count
            || self.previous_rgb.len() != rgb.len()
            || count != MODEL_WIDTH * MODEL_HEIGHT
            || rgb.len() != count * 3
            || elapsed >= Duration::from_millis(250)
        {
            self.clear();
            self.alpha.extend(current.map(clean_alpha));
            self.previous_rgb.extend_from_slice(rgb);
            self.loss_age.resize(count, 0.0);
            return;
        }
        self.change.resize(count, 0.0);
        for (i, change) in self.change.iter_mut().enumerate() {
            *change = (0..3)
                .map(|channel| {
                    let offset = channel * count + i;
                    (rgb[offset] - self.previous_rgb[offset]).abs()
                })
                .fold(0.0f32, f32::max);
        }
        let dt = elapsed.as_secs_f32();
        let loss_weight = (-dt / 0.18).exp();
        let gain_weight = (-dt / 0.08).exp();
        let motion_weight = (-dt / 0.006).exp();
        for (i, value) in current.enumerate() {
            let x = i % MODEL_WIDTH;
            let y = i / MODEL_WIDTH;
            // Nearby image changes also release an edge, avoiding a retained
            // silhouette immediately beside a moving hair/shoulder boundary.
            let mut change = 0.0f32;
            for ny in y.saturating_sub(1)..=(y + 1).min(MODEL_HEIGHT - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(MODEL_WIDTH - 1) {
                    change = change.max(self.change[ny * MODEL_WIDTH + nx]);
                }
            }
            let motion = ((change - 0.03) / 0.09).clamp(0.0, 1.0);
            let old = self.alpha[i];
            let new = clean_alpha(value);
            let foreground_loss = old > 0.65 && new < old - 0.15;
            if foreground_loss && motion < 0.1 {
                self.loss_age[i] += dt;
                if self.loss_age[i] < 0.08 {
                    continue;
                }
            } else {
                self.loss_age[i] = 0.0;
            }
            // Smooth stationary uncertainty, but blend toward a short time
            // constant with observed motion. No FPS cap or fixed-frame delay.
            let stable_weight = if new < old { loss_weight } else { gain_weight };
            let old_weight = stable_weight * (1.0 - motion) + motion_weight * motion;
            self.alpha[i] = old * old_weight + new * (1.0 - old_weight);
        }
        self.previous_rgb.copy_from_slice(rgb);
    }
}

/// Upscale a segmentation result once per inference result. The compositor
/// can then blend every camera frame with cheap integer arithmetic instead of
/// repeating bilinear mask sampling for every output pixel and video frame.
#[derive(Default)]
struct MaskResizer {
    dimensions: (u32, u32),
    x: Vec<(usize, usize, f32)>,
    y: Vec<(usize, usize, f32)>,
}
impl MaskResizer {
    fn resize_into(&mut self, mask: &[f32], width: u32, height: u32, output: &mut Vec<u8>) {
        output.resize(width as usize * height as usize, 0);
        if width == 0 || height == 0 || mask.len() != MODEL_WIDTH * MODEL_HEIGHT {
            output.fill(0);
            return;
        }
        if self.dimensions != (width, height) {
            let axis = |length: u32, model: usize| {
                (0..length)
                    .map(|position| {
                        let at = (position as f32 + 0.5) * model as f32 / length as f32 - 0.5;
                        let lo = at.floor().max(0.0) as usize;
                        (
                            lo,
                            (lo + 1).min(model - 1),
                            (at - lo as f32).clamp(0.0, 1.0),
                        )
                    })
                    .collect::<Vec<_>>()
            };
            self.x = axis(width, MODEL_WIDTH);
            self.y = axis(height, MODEL_HEIGHT);
            self.dimensions = (width, height);
        }
        for (row, &(y0, y1, fy)) in self.y.iter().enumerate() {
            let top_row = &mask[y0 * MODEL_WIDTH..(y0 + 1) * MODEL_WIDTH];
            let bottom_row = &mask[y1 * MODEL_WIDTH..(y1 + 1) * MODEL_WIDTH];
            let target = &mut output[row * width as usize..(row + 1) * width as usize];
            for (pixel, &(x0, x1, fx)) in target.iter_mut().zip(&self.x) {
                let top = top_row[x0] * (1.0 - fx) + top_row[x1] * fx;
                let bottom = bottom_row[x0] * (1.0 - fx) + bottom_row[x1] * fx;
                *pixel = ((top * (1.0 - fy) + bottom * fy) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn preprocess_into(frame: &CamFrame, input: &mut [f32]) -> bool {
    let sw = frame.width as usize;
    let sh = frame.height as usize;
    if sw == 0
        || sh == 0
        || sw.checked_mul(sh).and_then(|size| size.checked_mul(4)) != Some(frame.data.len())
        || input.len() != 3 * MODEL_WIDTH * MODEL_HEIGHT
    {
        return false;
    }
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
    true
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
    #[test]
    #[ignore = "Explicit synthetic timing probe; no camera capture or app launch"]
    fn camera_background_timing() {
        let frame = CamFrame {
            data: [40, 80, 120, 255].repeat(1280 * 720).into(),
            width: 1280,
            height: 720,
            sequence: 1,
        };
        let mut runtime = shared_model().unwrap().spawn().unwrap();
        let mut input = vec![0.0; 3 * MODEL_WIDTH * MODEL_HEIGHT];
        assert!(preprocess_into(&frame, &mut input));
        runtime
            .run(tvec!(Tensor::from_shape(
                &[1, 3, MODEL_HEIGHT, MODEL_WIDTH],
                &input
            )
            .unwrap()
            .into()))
            .unwrap();
        let mut stabilizer = MaskStabilizer::default();
        let mut resizer = MaskResizer::default();
        let mut mask = Vec::new();
        let mut timings = Vec::new();
        for _ in 0..8 {
            let started = Instant::now();
            assert!(preprocess_into(&frame, &mut input));
            let prepared = Instant::now();
            let result = runtime
                .run(tvec!(Tensor::from_shape(
                    &[1, 3, MODEL_HEIGHT, MODEL_WIDTH],
                    &input
                )
                .unwrap()
                .into()))
                .unwrap();
            let inferred = Instant::now();
            stabilizer.update(
                result[0]
                    .to_plain_array_view::<f32>()
                    .unwrap()
                    .iter()
                    .copied(),
                &input,
                Duration::from_millis(16),
            );
            resizer.resize_into(&stabilizer.alpha, frame.width, frame.height, &mut mask);
            let resized = Instant::now();
            let _ = composite_color(&frame, [1, 2, 3], &mask);
            let colored = Instant::now();
            let _ = composite(
                &frame,
                &box_blur(&frame.data, frame.width, frame.height, 9),
                &mask,
            );
            let blurred = Instant::now();
            timings.push([
                prepared.duration_since(started).as_secs_f64() * 1000.,
                inferred.duration_since(prepared).as_secs_f64() * 1000.,
                resized.duration_since(inferred).as_secs_f64() * 1000.,
                colored.duration_since(resized).as_secs_f64() * 1000.,
                blurred.duration_since(colored).as_secs_f64() * 1000.,
            ]);
        }
        for (index, label) in ["preprocess", "inference", "mask_resize", "color", "blur"]
            .iter()
            .enumerate()
        {
            let mut values = timings.iter().map(|r| r[index]).collect::<Vec<_>>();
            values.sort_by(f64::total_cmp);
            println!(
                "CAMERA_TIMING {label}: median_ms={:.3} max_ms={:.3}",
                values[4], values[7]
            );
        }
    }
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
            assert!(compositor
                .render_at(
                    &source(3, 250),
                    Some(&mask),
                    &settings,
                    now + Duration::from_millis(1100)
                )
                .is_none());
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
    fn stationary_hair_dropouts_do_not_punch_holes_in_foreground() {
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        let rgb = vec![0.2; count * 3];
        let mut filter = MaskStabilizer::default();
        filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
        for frame in 0..60 {
            let value = if frame % 2 == 0 { 0.1 } else { 1.0 };
            filter.update(
                vec![value; count].into_iter(),
                &rgb,
                Duration::from_millis(16),
            );
            assert!(filter.alpha[count / 2] > 0.99);
        }
    }

    #[test]
    fn observed_movement_releases_nearby_edges_immediately() {
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        let mut rgb = vec![0.2; count * 3];
        let mut filter = MaskStabilizer::default();
        filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
        let center = 128 * MODEL_WIDTH + 128;
        rgb[center] = 0.6;
        filter.update(
            vec![0.0; count].into_iter(),
            &rgb,
            Duration::from_millis(20),
        );
        assert!(filter.alpha[center] < 0.04);
        assert!(filter.alpha[center + 1] < 0.04);
        assert!(filter.alpha[0] > 0.99, "Unmoving regions stay stable");
        rgb[center] = 0.2;
        filter.update(
            vec![1.0; count].into_iter(),
            &rgb,
            Duration::from_millis(20),
        );
        assert!(filter.alpha[center] > 0.96);
    }

    #[test]
    fn persistent_reclassification_converges_and_stalls_reset_history() {
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        let rgb = vec![0.2; count * 3];
        let mut filter = MaskStabilizer::default();
        filter.update(vec![1.0; count].into_iter(), &rgb, Duration::ZERO);
        for _ in 0..40 {
            filter.update(
                vec![0.0; count].into_iter(),
                &rgb,
                Duration::from_millis(16),
            );
        }
        assert!(
            filter.alpha[0] < 0.05,
            "Do not permanently retain false foreground"
        );
        filter.update(
            vec![1.0; count].into_iter(),
            &rgb,
            Duration::from_millis(300),
        );
        assert_eq!(filter.alpha[0], 1.0);
        filter.clear();
        filter.update(vec![0.0; count].into_iter(), &rgb, Duration::ZERO);
        assert_eq!(filter.alpha[0], 0.0);
    }

    #[test]
    fn stationary_uncertainty_is_smoothed_at_multiple_inference_cadences() {
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        let rgb = vec![0.2; count * 3];
        for step_ms in [8, 16, 33, 100] {
            let mut filter = MaskStabilizer::default();
            filter.update(vec![0.5; count].into_iter(), &rgb, Duration::ZERO);
            filter.update(
                vec![0.6; count].into_iter(),
                &rgb,
                Duration::from_millis(step_ms),
            );
            assert!(filter.alpha[0] > 0.5 && filter.alpha[0] < clean_alpha(0.6));
        }
    }
    #[test]
    fn cached_bilinear_mask_resize_preserves_quality_and_reuses_storage() {
        let mask = (0..MODEL_WIDTH * MODEL_HEIGHT)
            .map(|i| (i % 137) as f32 / 136.0)
            .collect::<Vec<_>>();
        let mut resizer = MaskResizer::default();
        let mut out = Vec::new();
        resizer.resize_into(&mask, 320, 180, &mut out);
        let pointer = out.as_ptr();
        let x = resizer.x.as_ptr();
        let y = resizer.y.as_ptr();
        for row in 0..180 {
            for col in 0..320 {
                let gy = (row as f32 + 0.5) * MODEL_HEIGHT as f32 / 180.0 - 0.5;
                let y0 = gy.floor().max(0.0) as usize;
                let y1 = (y0 + 1).min(MODEL_HEIGHT - 1);
                let fy = (gy - y0 as f32).clamp(0.0, 1.0);
                let gx = (col as f32 + 0.5) * MODEL_WIDTH as f32 / 320.0 - 0.5;
                let x0 = gx.floor().max(0.0) as usize;
                let x1 = (x0 + 1).min(MODEL_WIDTH - 1);
                let fx = (gx - x0 as f32).clamp(0.0, 1.0);
                let top =
                    mask[y0 * MODEL_WIDTH + x0] * (1.0 - fx) + mask[y0 * MODEL_WIDTH + x1] * fx;
                let bottom =
                    mask[y1 * MODEL_WIDTH + x0] * (1.0 - fx) + mask[y1 * MODEL_WIDTH + x1] * fx;
                let reference = ((top * (1.0 - fy) + bottom * fy) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                assert!(out[row * 320 + col].abs_diff(reference) <= 1);
            }
        }
        resizer.resize_into(&mask, 320, 180, &mut out);
        assert_eq!(out.as_ptr(), pointer);
        assert_eq!(resizer.x.as_ptr(), x);
        assert_eq!(resizer.y.as_ptr(), y);
        resizer.resize_into(&mask, 180, 320, &mut out);
        assert_eq!(resizer.dimensions, (180, 320));
        assert_eq!(out.len(), 180 * 320);
        resizer.resize_into(&[], 180, 320, &mut out);
        assert!(out.iter().all(|v| *v == 0));
    }
    #[test]
    fn reusable_preprocessor_rejects_bad_frames_and_preserves_rgb_layout() {
        let mut input = vec![0.0; 3 * MODEL_WIDTH * MODEL_HEIGHT];
        let pointer = input.as_ptr();
        let frame = CamFrame {
            data: vec![10, 20, 30, 255].into(),
            width: 1,
            height: 1,
            sequence: 1,
        };
        assert!(preprocess_into(&frame, &mut input));
        assert_eq!(input[0], 30.0 / 255.0);
        assert_eq!(input[MODEL_WIDTH * MODEL_HEIGHT], 20.0 / 255.0);
        assert_eq!(input[2 * MODEL_WIDTH * MODEL_HEIGHT], 10.0 / 255.0);
        assert_eq!(input.as_ptr(), pointer);
        let mut invalid = frame;
        invalid.width = 0;
        assert!(!preprocess_into(&invalid, &mut input));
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
