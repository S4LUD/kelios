//! Non-blocking virtual-background pipeline for camera preview frames.

use std::path::Path;
use std::sync::{
    Arc, Mutex, RwLock,
    atomic::{AtomicBool, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use image::ImageReader;
#[cfg(test)]
use tract_onnx::prelude::{Tensor, tvec};

use crate::{CamFrame, CamSlot};

#[path = "background/inference.rs"]
mod inference;
#[path = "background/mask.rs"]
mod mask;
#[path = "background/edges.rs"]
mod edges;
#[path = "background/contour.rs"]
mod contour;
#[path = "background/feather.rs"]
mod feather;
#[path = "background/picture.rs"]
mod picture;
#[path = "background/pixels.rs"]
mod pixels;
#[path = "background/optics.rs"]
mod optics;
#[path = "background/defocus.rs"]
mod defocus;
#[path = "background/motion.rs"]
mod motion;
#[cfg(test)]
#[path = "background/release_tests.rs"]
mod release_tests;
#[cfg(test)]
#[path = "background/edge_tests.rs"]
mod edge_tests;

use inference::run_inference;
#[cfg(test)]
use inference::shared_model;
#[cfg(test)]
use mask::clean_alpha;
use mask::{MaskResizer, MaskStabilizer, preprocess_into};
use pixels::{
    composite, composite_color, mirror_bgra_in_place, mirrored_frame, scale_cover,
};
#[cfg(test)]
use pixels::box_blur;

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

#[derive(Clone)]
pub struct CameraEffects {
    pub avatar: Option<Arc<crate::avatar::AvatarConfig>>,
    pub background: BackgroundEffect,
    pub mirror: bool,
    pub picture: kelios_project::CameraPicture,
    pub zoom_percent: u16,
}
impl Default for CameraEffects {
    fn default()->Self {Self{avatar:None,background:BackgroundEffect::None,mirror:false,picture:Default::default(),zoom_percent:100}}
}

pub type BackgroundSettings = Arc<RwLock<CameraEffects>>;

#[derive(Clone)]
struct PersonMask {
    alpha: Arc<Vec<u8>>,
    // Keep the actual inference source so motion compensation can align its
    // silhouette to the newest camera pose without delaying camera capture.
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
    let avatar=crate::avatar::spawn_tracker(raw.clone(),settings.clone(),stop.clone())?;
    let masks = Arc::new(Mutex::new(None::<PersonMask>));
    let infer_raw = raw.clone();
    let infer_settings = settings.clone();
    let infer_stop = stop.clone();
    let infer_masks = masks.clone();
    let inference = match std::thread::Builder::new()
        .name("kelios-cam-mask".into())
        .spawn(move || run_inference(infer_raw, infer_masks, infer_settings, infer_stop))
        .context("could not start camera segmentation worker") {Ok(handle)=>handle,Err(error)=>{stop.store(true,Ordering::Release);let _=avatar.join();return Err(error);}};
    let compose_stop=stop.clone();
    let compositor = match std::thread::Builder::new()
        .name("kelios-cam-compose".into())
        .spawn(move || run_compositor(raw, output, masks, settings, compose_stop))
        .context("could not start camera compositor worker") {Ok(handle)=>handle,Err(error)=>{stop.store(true,Ordering::Release);let _=inference.join();let _=avatar.join();return Err(error);}};
    Ok(vec![inference, compositor, avatar])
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
        // Keep publication and mode changes ordered. Never publish a raw
        // render that was started before Avatar was enabled.
        let effects = settings.read().unwrap();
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
    picture: kelios_project::CameraPicture,
    zoom_percent: u16,
}
#[derive(Default)]
struct BackgroundCompositor {
    avatar: crate::avatar::AvatarRenderer,
    motion: motion::MaskMotion,
    picture: picture::PictureProcessor,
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
        if let Some(avatar)=&effects.avatar {
            self.last=None;
            self.last_good=None;
            let mut frame=self.avatar.render(raw,avatar,now)?;
            self.sequence=self.sequence.saturating_add(1);
            frame.sequence=self.sequence;
            return Some(frame);
        }
        // Drop GPU model resources promptly when avatar mode is turned off.
        self.avatar=crate::avatar::AvatarRenderer::default();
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
            picture: effects.picture,
            zoom_percent: effects.zoom_percent,
        };
        if self.last == Some(key) {
            return None;
        }
        if !matches!(effect, EffectKey::Image(..)) {
            self.cached_image_key = (0, 0, 0);
            self.cached_image.clear();
        }
        if matches!(effect, EffectKey::None) {
            self.motion.clear();
            let adjusted = optics::zoom_frame(&self.picture.apply(raw, effects.picture),effects.zoom_percent);
            let mut frame = if effects.mirror {
                mirrored_frame(&adjusted)
            } else {
                adjusted
            };
            self.last = Some(key);
            self.sequence = self.sequence.saturating_add(1);
            frame.sequence = self.sequence;
            return Some(frame);
        }
        // Before the first mask (or after a dimension change), show an opaque
        // safe placeholder. Never reuse the previous raw output while waiting.
        let aligned=source.zip(mask).and_then(|(frame,mask)|self.motion.align(frame,mask));
        let alpha=aligned.or_else(||mask.map(|mask|mask.alpha.as_slice()));
        // Apply looks to the foreground only, after motion estimation. The
        // model, prediction, and replacement background use original pixels.
        let adjusted = source.map(|frame| self.picture.apply(frame, effects.picture));
        let pixels = match &effects.background {
            BackgroundEffect::Blur if source.is_none() => [24, 25, 29, 255].repeat(bytes / 4),
            BackgroundEffect::None => unreachable!(),
            BackgroundEffect::Blur => {
                let frame = source.unwrap();
                let background = defocus::background_blur(&frame.data, frame.width, frame.height, alpha.unwrap());
                composite(adjusted.as_ref().unwrap(), &background, alpha.unwrap())
            }
            BackgroundEffect::Color(rgb) => match source {
                Some(_) => composite_color(adjusted.as_ref().unwrap(), *rgb, alpha.unwrap()),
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
                    Some(_) => composite(adjusted.as_ref().unwrap(), &self.cached_image, alpha.unwrap()),
                    None => self.cached_image.clone(),
                }
            }
        };
        self.last = Some(key);
        // Publication identity is independent of capture identity: effect and
        // mirror changes must reach consumers even if the camera is paused.
        self.sequence = self.sequence.saturating_add(1);
        let mut frame=optics::zoom_frame(&CamFrame {
            data: pixels.into(),
            width: raw.width,
            height: raw.height,
            sequence: self.sequence,
        },effects.zoom_percent);
        if effects.mirror {mirror_bgra_in_place(Arc::make_mut(&mut frame.data),raw.width,raw.height);}
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avatar_and_camera_zoom_are_isolated_and_raw_tracking_pixels_stay_unchanged(){
        let raw=CamFrame{data:[20,60,140,255].repeat(80*60).into(),width:80,height:60,sequence:1};
        let original=raw.data.clone();let avatar=Arc::new(crate::avatar::AvatarConfig::waiting());
        avatar.zoom_percent.store(225,Ordering::Release);
        let normal=CameraEffects{avatar:Some(avatar.clone()),zoom_percent:100,..Default::default()};
        let zoomed=CameraEffects{zoom_percent:300,..normal.clone()};
        let now=Instant::now();
        let a=BackgroundCompositor::default().render_at(&raw,None,&normal,now).unwrap();
        let b=BackgroundCompositor::default().render_at(&raw,None,&zoomed,now).unwrap();
        assert_eq!(a.data,b.data,"Webcam zoom leaked into avatar composition");
        assert_eq!(raw.data,original,"Avatar processing modified raw tracker input");
        assert_eq!(avatar.zoom_percent.load(Ordering::Acquire),225);
        assert_eq!(normal.zoom_percent,100);assert_eq!(zoomed.zoom_percent,300);
    }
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
        let mut feather = feather::MaskFeather::default();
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
            feather.apply(&mut mask, frame.width, frame.height);
            let feathered = Instant::now();
            let _ = composite_color(&frame, [1, 2, 3], &mask);
            let colored = Instant::now();
            let _ = composite(
                &frame,
                &optics::defocus(&frame.data, frame.width, frame.height),
                &mask,
            );
            let blurred = Instant::now();
            timings.push([
                prepared.duration_since(started).as_secs_f64() * 1000.,
                inferred.duration_since(prepared).as_secs_f64() * 1000.,
                resized.duration_since(inferred).as_secs_f64() * 1000.,
                feathered.duration_since(resized).as_secs_f64() * 1000.,
                colored.duration_since(feathered).as_secs_f64() * 1000.,
                blurred.duration_since(colored).as_secs_f64() * 1000.,
            ]);
        }
        for (index, label) in ["preprocess", "inference", "mask_resize", "mask_feather", "color", "blur"]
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
                ..Default::default()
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
                if matches!(settings.background,BackgroundEffect::Blur) {
                    // This 2-pixel fixture has only one background sample.
                    // Person-aware blur must not mix the other (person) pixel in.
                    assert_eq!(output.data[0],raw.data[0]);
                } else {assert_ne!(output.data[0], raw.data[0]);}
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
                ..Default::default()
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
                ..Default::default()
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
            ..Default::default()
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
            ..Default::default()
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
    fn small_stationary_edge_uncertainty_stays_smooth_without_retaining_old_classes() {
        let count = MODEL_WIDTH * MODEL_HEIGHT;
        let rgb = vec![0.2; count * 3];
        let mut filter = MaskStabilizer::default();
        filter.update(vec![0.7; count].into_iter(), &rgb, Duration::ZERO);
        for frame in 0..60 {
            let value = if frame % 2 == 0 { 0.65 } else { 0.7 };
            let previous=filter.alpha[count/2];
            filter.update(
                vec![value; count].into_iter(),
                &rgb,
                Duration::from_millis(16),
            );
            let alpha=filter.alpha[count/2];
            assert!((clean_alpha(0.65)..=clean_alpha(0.7)).contains(&alpha));
            assert!((alpha-previous).abs()<0.05);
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
        let mut current=vec![1.0;count];current[center]=0.0;current[center+1]=0.0;
        filter.update(
            current.into_iter(),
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
