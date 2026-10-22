//! Bounded, self-contained VRM 1.0 importer and native offscreen renderer.
//! No scripts, network resources, external textures or Blender runtime.
mod gpu;
mod model;
mod pose;
#[cfg(test)]
mod tests;
use super::TrackingState;
pub use model::Model;
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
pub struct VrmAvatar {
    pub name: String,
    pub authors: String,
    pub error: Mutex<Option<String>>,
    pub calibrated: std::sync::atomic::AtomicBool,
    inner: Mutex<gpu::Renderer>,
}
impl VrmAvatar {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)?;
        Self::from_bytes(&bytes)
    }
    pub fn from_bytes(bytes: &[u8]) -> anyhow::Result<Self> {
        let model = Model::load(bytes)?;
        let (name, authors) = (model.name.clone(), model.authors.clone());
        let mut renderer = gpu::Renderer::new(model)?;
        // Validate shaders, textures and readback before replacing a working avatar.
        renderer.render(
            &TrackingState {
                eye_left: 1.0,
                eye_right: 1.0,
                ..Default::default()
            },
            Instant::now(),
        )?;
        Ok(Self {
            name,
            authors,
            error: Mutex::new(None),
            calibrated: std::sync::atomic::AtomicBool::new(false),
            inner: Mutex::new(renderer),
        })
    }
    pub fn render(&self, tracking: &TrackingState, now: Instant) -> anyhow::Result<Vec<u8>> {
        self.render_framed(tracking,now,100,0)
    }
    pub fn recenter(&self)->anyhow::Result<()>{
        self.inner.lock().map_err(|_|anyhow::anyhow!("Avatar renderer stopped."))?.recenter();
        self.calibrated.store(false,std::sync::atomic::Ordering::Release);Ok(())
    }
    pub fn render_framed(&self, tracking:&TrackingState, now:Instant, zoom_percent:u16, vertical_percent:i16)->anyhow::Result<Vec<u8>>{
        anyhow::ensure!((100..=300).contains(&zoom_percent)&&(-100..=100).contains(&vertical_percent),"Invalid avatar framing.");
        if let Some(error) = self.error.lock().unwrap().as_ref() {
            // Do not repeatedly submit work to a lost/unusable GPU device.
            anyhow::bail!("{error}");
        }
        let mut tracking = tracking.clone();
        if !tracking
            .updated
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(500))
        {
            tracking.eyes_open = 1.0;
            tracking.eye_left = 1.0;
            tracking.eye_right = 1.0;
            tracking.mouth_open = 0.0;
            tracking.rotation = None;
        }
        let mut renderer=self.inner.lock().map_err(|_|anyhow::anyhow!("Avatar renderer stopped."))?;
        let result=renderer.render_framed(&tracking,now,zoom_percent,vertical_percent);
        self.calibrated.store(renderer.calibrated(),std::sync::atomic::Ordering::Release);
        *self.error.lock().unwrap() = result.as_ref().err().map(ToString::to_string);
        result
    }
}
