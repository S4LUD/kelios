//! Local OpenSeeFace tracking and a camera-safe four-state avatar renderer.
//! Raw camera frames are only sent to a child process on this device.
use crate::{BackgroundSettings, CamFrame, CamSlot};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicU16, AtomicI32, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
#[path = "avatar/tracker.rs"]
mod tracker;
pub mod vrm;
pub use tracker::decode_packet;

pub const SPRITE_NAMES: [&str; 4] = ["idle.png", "blink.png", "talk.png", "talk-blink.png"];
#[derive(Clone, Debug, Default)]
pub struct TrackingState {
    pub updated: Option<Instant>,
    pub eyes_open: f32,
    pub mouth_open: f32,
    pub eye_left: f32,
    pub eye_right: f32,
    pub rotation: Option<[f32; 4]>,
    pub error: Option<String>,
}
pub struct AvatarConfig {
    pub runtime: Option<PathBuf>,
    pub sprites: Option<Arc<Sprites>>,
    pub vrm: Option<Arc<vrm::VrmAvatar>>,
    pub vertical_percent: AtomicI32,
    pub zoom_percent: AtomicU16,
    pub tracking: Mutex<TrackingState>,
}
impl AvatarConfig {
    pub fn waiting() -> Self {
        Self {
            runtime: None,
            sprites: None,
            vrm: None,
            vertical_percent: AtomicI32::new(0),
            zoom_percent: AtomicU16::new(100),
            tracking: Mutex::new(TrackingState::default()),
        }
    }
    pub fn new(runtime: PathBuf, sprites: Option<Arc<Sprites>>) -> Self {
        Self {
            runtime: Some(runtime),
            sprites,
            vrm: None,
            vertical_percent: AtomicI32::new(0),
            zoom_percent: AtomicU16::new(100),
            tracking: Mutex::new(TrackingState::default()),
        }
    }
}
pub struct Sprites {
    frames: [Vec<u8>; 4],
    width: u32,
    height: u32,
}
pub fn load_sprites(folder: &Path) -> anyhow::Result<Arc<Sprites>> {
    let mut frames = Vec::new();
    let mut size = None;
    for name in SPRITE_NAMES {
        let path = folder.join(name);
        anyhow::ensure!(
            std::fs::metadata(&path)?.len() <= 8 * 1024 * 1024,
            "Each avatar PNG must be at most 8 MB."
        );
        let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
        anyhow::ensure!(
            reader.format() == Some(image::ImageFormat::Png),
            "Avatar states must be PNG files."
        );
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(2048);
        limits.max_image_height = Some(2048);
        limits.max_alloc = Some(32 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode()?.to_rgba8();
        anyhow::ensure!(
            image.width() > 0 && image.height() > 0,
            "Avatar images must not be empty."
        );
        let dimensions = image.dimensions();
        if let Some(size) = size {
            anyhow::ensure!(
                size == dimensions,
                "All four avatar images must have the same dimensions."
            );
        } else {
            size = Some(dimensions);
        }
        let mut pixels = image.into_raw();
        for px in pixels.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        frames.push(pixels);
    }
    let (width, height) = size.unwrap();
    Ok(Arc::new(Sprites {
        frames: frames.try_into().ok().unwrap(),
        width,
        height,
    }))
}

#[derive(Default)]
pub struct AvatarRenderer {
    last: Option<(usize, u64, usize, u32, u32)>,
    cached: Option<(Arc<AvatarConfig>, u32, u32, usize, Arc<[u8]>)>,
    sequence: u64,
    blink: bool,
    talking: bool,
    vrm_last: Option<Instant>,
    vrm_config: Option<Arc<AvatarConfig>>,
    vrm_pixels: Option<Arc<[u8]>>,
}
impl AvatarRenderer {
    pub fn render(
        &mut self,
        raw: &CamFrame,
        config: &Arc<AvatarConfig>,
        now: Instant,
    ) -> Option<CamFrame> {
        self.render_with_zoom(raw,config,now,config.zoom_percent.load(Ordering::Acquire))
    }
    fn render_with_zoom(
        &mut self, raw:&CamFrame, config:&Arc<AvatarConfig>, now:Instant, zoom_percent:u16,
    )->Option<CamFrame>{
        let area = (raw.width as usize).checked_mul(raw.height as usize)?;
        if area == 0 || area > 4096 * 4096 || raw.data.len() != area.checked_mul(4)? {
            return None;
        }
        if let Some(model) = &config.vrm {
            if self.vrm_config.as_ref().is_none_or(|c| !Arc::ptr_eq(c, config)) {
                self.vrm_config=Some(config.clone());self.vrm_last=None;self.vrm_pixels=None;
            }
            // Bound render/readback cost independently of webcam frame rate.
            if self.vrm_last.is_some_and(|last| now.saturating_duration_since(last)<Duration::from_millis(33)) {return None;}
            self.vrm_last=Some(now);
            let tracking=config.tracking.lock().unwrap().clone();
            match model.render_framed(&tracking,now,zoom_percent,config.vertical_percent.load(Ordering::Acquire) as i16) {
                Ok(pixels)=>self.vrm_pixels=Some(pixels.into()),
                Err(error)=>{config.tracking.lock().unwrap().error=Some(format!("Cannot render 3D avatar: {error}"));}
            }
            self.sequence=self.sequence.saturating_add(1);
            // Keep camera dimensions stable across image/3D switches so the
            // recorder never has to crop a new square model into an old track.
            let pixels=self.vrm_pixels.clone().unwrap_or_else(||vec![0;512*512*4].into());
            let size=raw.width.min(raw.height);
            let square=crate::alpha::resize(&CamFrame{data:pixels,width:512,height:512,sequence:self.sequence},size,size)?;
            let mut output=vec![0;area*4];let ox=(raw.width-size)/2;let oy=(raw.height-size)/2;
            for row in 0..size as usize {let start=((row+oy as usize)*raw.width as usize+ox as usize)*4;output[start..start+size as usize*4].copy_from_slice(&square.data[row*size as usize*4..(row+1)*size as usize*4]);}
            // A renderer failure freezes the last safe avatar; never reveal webcam.
            return Some(CamFrame{data:output.into(),width:raw.width,height:raw.height,sequence:self.sequence});
        }
        self.vrm_config=None;self.vrm_pixels=None;self.vrm_last=None;
        let state = config.tracking.lock().unwrap().clone();
        let fresh = state.updated.is_some_and(|time| {
            now.checked_duration_since(time)
                .is_some_and(|age| age < Duration::from_millis(500))
        });
        if fresh {
            self.blink = if self.blink {
                state.eyes_open < 0.4
            } else {
                state.eyes_open < 0.25
            };
            self.talking = if self.talking {
                state.mouth_open > 0.12
            } else {
                state.mouth_open > 0.25
            };
        } else {
            self.blink = false;
            self.talking = false;
        }
        let index = usize::from(self.blink) + 2 * usize::from(self.talking);
        let key = (
            Arc::as_ptr(config) as usize,
            raw.sequence,
            index,
            raw.width,
            raw.height,
        );
        if self.last == Some(key) {
            return None;
        }
        self.last = Some(key);
        self.sequence = self.sequence.saturating_add(1);
        if let Some((previous, width, height, state, pixels)) = &self.cached {
            if Arc::ptr_eq(previous, config)
                && *width == raw.width
                && *height == raw.height
                && *state == index
            {
                return Some(CamFrame {
                    data: pixels.clone(),
                    width: raw.width,
                    height: raw.height,
                    sequence: self.sequence,
                });
            }
        }
        let (w, h) = (raw.width as usize, raw.height as usize);
        let mut pixels = vec![0;w*h*4];
        if let Some(sprites) = &config.sprites {
            let scale =
                (w as f64 / f64::from(sprites.width)).min(h as f64 / f64::from(sprites.height));
            let sw = (f64::from(sprites.width) * scale).round().max(1.0) as usize;
            let sh = (f64::from(sprites.height) * scale).round().max(1.0) as usize;
            let (ox, oy) = ((w - sw.min(w)) / 2, (h - sh.min(h)) / 2);
            for y in 0..sh.min(h) {
                for x in 0..sw.min(w) {
                    let sx = (x * sprites.width as usize / sw).min(sprites.width as usize - 1);
                    let sy = (y * sprites.height as usize / sh).min(sprites.height as usize - 1);
                    let src = &sprites.frames[index][(sy * sprites.width as usize + sx) * 4..][..4];
                    let dest = &mut pixels[((y + oy) * w + x + ox) * 4..][..4];
                    dest.copy_from_slice(src);
                }
            }
        } else {
            // Original procedural artwork: no third-party avatar image required.
            for y in 0..h {
                for x in 0..w {
                    let nx = (x as f64 - w as f64 * 0.5) / h as f64;
                    let ny = (y as f64 - h as f64 * 0.5) / h as f64;
                    let mut color = None;
                    if nx * nx + (ny + 0.04).powi(2) < 0.31f64.powi(2) {
                        color = Some([244, 229, 168, 255]);
                    }
                    let eye = (nx.abs() - 0.105).abs();
                    if if self.blink {
                        eye < 0.045 && (ny + 0.075).abs() < 0.009
                    } else {
                        (eye / 0.022).powi(2) + ((ny + 0.075) / 0.035).powi(2) < 1.0
                    } {
                        color = Some([50, 42, 35, 255]);
                    }
                    if if self.talking {
                        (nx / 0.055).powi(2) + ((ny - 0.075) / 0.065).powi(2) < 1.0
                    } else {
                        nx.abs() < 0.055 && (ny - 0.09).abs() < 0.008
                    } {
                        color = Some([50, 42, 35, 255]);
                    }
                    if let Some(color) = color {
                        pixels[(y * w + x) * 4..][..4].copy_from_slice(&color);
                    }
                }
            }
        }
        let pixels: Arc<[u8]> = pixels.into();
        self.cached = Some((config.clone(), raw.width, raw.height, index, pixels.clone()));
        Some(CamFrame {
            data: pixels,
            width: raw.width,
            height: raw.height,
            sequence: self.sequence,
        })
    }
}

pub fn spawn_tracker(
    raw: CamSlot,
    settings: BackgroundSettings,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<JoinHandle<()>> {
    Ok(std::thread::Builder::new()
        .name("kelios-avatar".into())
        .spawn(move || {
            while !stop.load(Ordering::Acquire) {
                let config = settings.read().unwrap().avatar.clone();
                let Some(config) = config.filter(|config| config.runtime.is_some()) else {
                    std::thread::sleep(Duration::from_millis(40));
                    continue;
                };
                if let Err(error) =
                    tracker::run(raw.clone(), settings.clone(), stop.clone(), config.clone())
                {
                    let mut tracking = config.tracking.lock().unwrap();
                    tracking.updated = None;
                    tracking.error = Some(format!(
                        "Avatar tracking stopped: {error:#}. Turn Avatar off and on to retry."
                    ));
                }
                while !stop.load(Ordering::Acquire)
                    && settings
                        .read()
                        .unwrap()
                        .avatar
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &config))
                {
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        })?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(sequence: u64) -> CamFrame {
        CamFrame {
            data: vec![255; 480 * 270 * 4].into(),
            width: 480,
            height: 270,
            sequence,
        }
    }
    #[test]
    fn avatar_never_falls_back_to_raw_and_tracking_expires() {
        let config = Arc::new(AvatarConfig::waiting());
        let mut renderer = AvatarRenderer::default();
        let now = Instant::now();
        let raw = frame(1);
        let idle = renderer.render(&raw, &config, now).unwrap();
        assert_ne!(idle.data, raw.data);
        assert_eq!(idle.data.len(), raw.data.len());
        assert!(idle.data.chunks_exact(4).any(|p| p[3] == 255));
        assert!(idle.data.chunks_exact(4).any(|p| p[3] == 0));
        assert!(renderer.render(&raw, &config, now).is_none());
        *config.tracking.lock().unwrap() = TrackingState {
            updated: Some(now),
            eyes_open: 0.0,
            mouth_open: 1.0,
            error: None,
            ..Default::default()
        };
        let speaking = renderer.render(&raw, &config, now).unwrap();
        assert_ne!(speaking.data, idle.data);
        let stale = renderer
            .render(&raw, &config, now + Duration::from_secs(1))
            .unwrap();
        assert_eq!(stale.data, idle.data);
        let mut invalid = frame(2);
        invalid.width = 0;
        assert!(renderer.render(&invalid, &config, now).is_none());
    }
    #[test]
    fn expression_hysteresis_prevents_threshold_flicker() {
        let config = Arc::new(AvatarConfig::waiting());
        let mut renderer = AvatarRenderer::default();
        let now = Instant::now();
        for (sequence, eyes, mouth, blink, talk) in [
            (1, 0.24, 0.26, true, true),
            (2, 0.30, 0.20, true, true),
            (3, 0.41, 0.11, false, false),
            (4, 0.30, 0.20, false, false),
        ] {
            *config.tracking.lock().unwrap() = TrackingState {
                updated: Some(now),
                eyes_open: eyes,
                mouth_open: mouth,
                error: None,
                ..Default::default()
            };
            renderer.render(&frame(sequence), &config, now).unwrap();
            assert_eq!(renderer.blink, blink);
            assert_eq!(renderer.talking, talk);
        }
    }
    #[test]
    fn custom_sprites_are_aspect_fitted_and_preserve_straight_alpha() {
        let sprites = Arc::new(Sprites {
            width: 1,
            height: 1,
            frames: [
                vec![0, 0, 255, 128],
                vec![0, 255, 0, 255],
                vec![255, 0, 0, 255],
                vec![255, 255, 0, 255],
            ],
        });
        let config = Arc::new(AvatarConfig {
            runtime: None,
            sprites: Some(sprites),
            vrm: None,
            vertical_percent: AtomicI32::new(0),
            zoom_percent: AtomicU16::new(100),
            tracking: Mutex::new(TrackingState::default()),
        });
        let mut renderer = AvatarRenderer::default();
        let now = Instant::now();
        let raw = frame(1);
        let idle = renderer.render(&raw, &config, now).unwrap();
        let center = &idle.data[(135 * 480 + 240) * 4..][..4];
        assert_eq!(center, &[0, 0, 255, 128]);
        assert_eq!(&idle.data[..4], &[0, 0, 0, 0]);
        *config.tracking.lock().unwrap() = TrackingState {
            updated: Some(now),
            eyes_open: 0.0,
            mouth_open: 1.0,
            error: None,
            ..Default::default()
        };
        let talking = renderer.render(&raw, &config, now).unwrap();
        assert_eq!(
            &talking.data[(135 * 480 + 240) * 4..][..4],
            &[255, 255, 0, 255]
        );
    }
    #[test]
    #[ignore = "Starts explicitly downloaded OpenSeeFace with synthetic frames, not a webcam"]
    fn real_worker_consumes_frames_and_cancels() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/openseeface/runtime-v1.20.5")
            .canonicalize()
            .unwrap();
        let config = Arc::new(AvatarConfig::new(root, None));
        let raw = Arc::new(Mutex::new(Some(frame(1))));
        let settings = Arc::new(std::sync::RwLock::new(crate::CameraEffects {
            avatar: Some(config.clone()),
            ..Default::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = spawn_tracker(raw.clone(), settings, stop.clone()).unwrap();
        for sequence in 2..242 {
            raw.lock().unwrap().as_mut().unwrap().sequence = sequence;
            std::thread::sleep(Duration::from_millis(100));
            if let Some(error) = config.tracking.lock().unwrap().error.clone() {
                stop.store(true, Ordering::Release);
                worker.join().unwrap();
                panic!("{error}");
            }
        }
        let start = Instant::now();
        stop.store(true, Ordering::Release);
        worker.join().unwrap();
        assert!(start.elapsed() < Duration::from_secs(3));
    }
}
