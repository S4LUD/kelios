//! Windows source-picker presentation. Textures never leave the GPU.
use super::*;
use std::collections::{HashMap, HashSet};
use windows::Win32::Graphics::{
    DirectComposition::*,
    Dxgi::{
        Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT, DXGI_FORMAT_R8G8B8A8_UNORM},
        DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT_DO_NOT_WAIT, DXGI_SCALING_STRETCH,
        DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIFactory2, IDXGISwapChain1,
    },
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PM_REMOVE, PeekMessageW};
include!("gpu_preview_feed.rs");
include!("gpu_preview_media.rs");

#[derive(Clone, Debug, PartialEq)]
pub struct GpuPreviewTile {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// Visible rectangle in tile-local coordinates, after DOM clipping.
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub cover: bool,
    pub radius_x: f32,
    pub radius_y: f32,
}

#[derive(Clone)]
pub struct GpuPreviewPixels {
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    pub sequence: u64,
    pub rgba: bool,
    pub preserve_alpha: bool,
    pub retain_idle: bool,
}
pub type GpuPreviewFeed = Arc<dyn Fn(&str) -> Option<GpuPreviewPixels> + Send + Sync>;

pub struct GpuPreviewHost {
    pending: Arc<Mutex<Option<Vec<GpuPreviewTile>>>>,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl GpuPreviewHost {
    /// The caller supplies its own trusted top-level window handle.
    pub fn start(window: isize) -> Result<Self> {
        Self::start_inner(window, None, None)
    }
    pub fn start_with_feed(window: isize, feed: GpuPreviewFeed) -> Result<Self> {
        Self::start_inner(window, Some(feed), None)
    }
    pub fn start_with_media(window: isize, media: GpuMediaControl) -> Result<Self> {
        Self::start_inner(window, None, Some(media))
    }
    fn start_inner(
        window: isize,
        feed: Option<GpuPreviewFeed>,
        media: Option<GpuMediaControl>,
    ) -> Result<Self> {
        let pending = Arc::new(Mutex::new(None));
        let statuses = Arc::new(Mutex::new(HashMap::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel();
        let p = pending.clone();
        let s = statuses.clone();
        let canceled = stop.clone();
        let worker = thread::Builder::new()
            .name("kelios-gpu-previews".into())
            .spawn(move || {
                if let Err(error) = run(window, p, s, canceled, &tx, feed, media) {
                    let _ = tx.send(Err(error.to_string()));
                    tracing::warn!("native GPU preview renderer stopped: {error:#}");
                }
            })?;
        let mut host = Self {
            pending,
            statuses,
            stop,
            worker: Some(worker),
        };
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(host),
            result => {
                host.stop.store(true, Ordering::Release);
                // Initialization could be stuck in the graphics driver. Do
                // not block caller teardown; the worker owns all COM cleanup.
                host.worker.take();
                bail!("GPU preview initialization failed: {result:?}")
            }
        }
    }
    pub fn update(&self, tiles: Vec<GpuPreviewTile>) -> HashMap<String, i8> {
        if self.worker.as_ref().is_none_or(JoinHandle::is_finished) {
            return tiles.into_iter().map(|tile| (tile.id, -1)).collect();
        }
        *self.pending.lock().unwrap() = Some(tiles);
        self.statuses.lock().unwrap().clone()
    }
}
impl Drop for GpuPreviewHost {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Renderer {
    device: ID3D11Device,
    direct: IDirect3DDevice,
    context: ID3D11DeviceContext,
    composition: IDCompositionDevice,
    factory: IDXGIFactory2,
}
struct TileState {
    renderer: Arc<Renderer>,
    swap: IDXGISwapChain1,
    image: IDCompositionVisual,
    container: IDCompositionVisual,
    scale: IDCompositionScaleTransform,
    clip: IDCompositionRectangleClip,
    size: (u32, u32),
    tile: GpuPreviewTile,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
}
// All WGC events use this worker's dispatcher, never the free-threaded pool.
// COM state is created, accessed and destroyed on that same worker. The
// wrapper satisfies TypedEventHandler's Send/Sync without moving COM state.
struct EventState(Arc<Mutex<TileState>>);
unsafe impl Send for EventState {}
unsafe impl Sync for EventState {}
impl EventState {
    fn frame(&self, pool: &Direct3D11CaptureFramePool) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        match state.frame(pool) {
            Ok(()) => Ok(()),
            Err(error) => {
                state
                    .statuses
                    .lock()
                    .unwrap()
                    .insert(state.tile.id.clone(), -1);
                unsafe {
                    let _ = state.container.RemoveAllVisuals();
                    let _ = state.renderer.composition.Commit();
                }
                Err(error)
            }
        }
    }
}
struct Source {
    session: windows::Graphics::Capture::GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    token: i64,
    state: Arc<Mutex<TileState>>,
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl TileState {
    fn layout(&mut self, tile: GpuPreviewTile) -> Result<()> {
        self.tile = tile;
        let t = &self.tile;
        let sx = t.width / self.size.0.max(1) as f32;
        let sy = t.height / self.size.1.max(1) as f32;
        let factor = if t.cover { sx.max(sy) } else { sx.min(sy) };
        unsafe {
            self.container.SetOffsetX2(t.x)?;
            self.container.SetOffsetY2(t.y)?;
            self.clip.SetLeft2(t.left)?;
            self.clip.SetTop2(t.top)?;
            self.clip.SetRight2(t.right)?;
            self.clip.SetBottom2(t.bottom)?;
            self.clip.SetTopLeftRadiusX2(t.radius_x)?;
            self.clip.SetTopLeftRadiusY2(t.radius_y)?;
            self.clip.SetTopRightRadiusX2(t.radius_x)?;
            self.clip.SetTopRightRadiusY2(t.radius_y)?;
            self.clip.SetBottomLeftRadiusX2(t.radius_x)?;
            self.clip.SetBottomLeftRadiusY2(t.radius_y)?;
            self.clip.SetBottomRightRadiusX2(t.radius_x)?;
            self.clip.SetBottomRightRadiusY2(t.radius_y)?;
            self.scale.SetScaleX2(factor)?;
            self.scale.SetScaleY2(factor)?;
            self.image
                .SetOffsetX2((t.width - self.size.0 as f32 * factor) * 0.5)?;
            self.image
                .SetOffsetY2((t.height - self.size.1 as f32 * factor) * 0.5)?;
        }
        Ok(())
    }
    fn frame(&mut self, pool: &Direct3D11CaptureFramePool) -> Result<()> {
        let Ok(frame) = pool.TryGetNextFrame() else {
            return Ok(());
        };
        let size = frame.ContentSize()?;
        if size.Width <= 0 || size.Height <= 0 {
            return Ok(());
        }
        let new_size = (size.Width as u32, size.Height as u32);
        let resized = new_size != self.size;
        if resized {
            unsafe {
                self.swap.ResizeBuffers(
                    2,
                    new_size.0,
                    new_size.1,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG(0),
                )?;
            }
            self.size = new_size;
            self.layout(self.tile.clone())?;
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        unsafe {
            let texture: ID3D11Texture2D = access.GetInterface()?;
            let output: ID3D11Texture2D = self.swap.GetBuffer(0)?;
            let region = D3D11_BOX {
                left: 0,
                top: 0,
                front: 0,
                right: new_size.0,
                bottom: new_size.1,
                back: 1,
            };
            self.renderer.context.CopySubresourceRegion(
                &output,
                0,
                0,
                0,
                0,
                &texture,
                0,
                Some(&region),
            );
            let result = self.swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT);
            if result != DXGI_ERROR_WAS_STILL_DRAWING {
                result.ok()?;
            }
            self.renderer.composition.Commit()?;
        }
        drop(frame);
        if resized {
            pool.Recreate(
                &self.renderer.direct,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                size,
            )?;
        }
        self.statuses
            .lock()
            .unwrap()
            .insert(self.tile.id.clone(), 1);
        Ok(())
    }
}

fn source(
    renderer: Arc<Renderer>,
    tile: GpuPreviewTile,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
) -> Result<Source> {
    let interop: IGraphicsCaptureItemInterop =
        factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = match resolve_capture_target(Some(&tile.id))? {
        CaptureTarget::Display { handle, .. } => {
            unsafe { interop.CreateForMonitor(HMONITOR(handle as *mut _)) }?
        }
        CaptureTarget::Window { handle, .. } => {
            unsafe { interop.CreateForWindow(HWND(handle as *mut _)) }?
        }
        _ => bail!("GPU picker supports displays and windows"),
    };
    let size = item.Size()?;
    if size.Width <= 0 || size.Height <= 0 {
        bail!("source has no visible dimensions");
    }
    let pool = Direct3D11CaptureFramePool::Create(
        &renderer.direct,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsCursorCaptureEnabled(false);
    let _ = session.SetIsBorderRequired(false);
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: size.Width as u32,
        Height: size.Height as u32,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: DXGI_ALPHA_MODE_IGNORE,
        ..Default::default()
    };
    let (swap, container, image, scale, clip) = unsafe {
        let swap = renderer
            .factory
            .CreateSwapChainForComposition(&renderer.device, &desc, None)?;
        let container = renderer.composition.CreateVisual()?;
        let image = renderer.composition.CreateVisual()?;
        let scale = renderer.composition.CreateScaleTransform()?;
        let clip = renderer.composition.CreateRectangleClip()?;
        image.SetContent(&swap)?;
        image.SetTransform(&scale)?;
        container.SetClip(&clip)?;
        container.AddVisual(&image, false, None)?;
        (swap, container, image, scale, clip)
    };
    let state = Arc::new(Mutex::new(TileState {
        renderer,
        swap,
        container,
        image,
        scale,
        clip,
        size: (size.Width as u32, size.Height as u32),
        tile: tile.clone(),
        statuses,
    }));
    state.lock().unwrap().layout(tile)?;
    let events = EventState(state.clone());
    let callback = windows::Foundation::TypedEventHandler::<
        Direct3D11CaptureFramePool,
        windows::core::IInspectable,
    >::new(move |pool, _| {
        if let Some(pool) = &*pool {
            if let Err(e) = events.frame(pool) {
                tracing::warn!("GPU preview frame failed: {e:#}");
            }
        }
        Ok(())
    });
    let token = pool.FrameArrived(&callback)?;
    let source = Source {
        session,
        pool,
        token,
        state,
    };
    source.session.StartCapture()?;
    Ok(source)
}

fn run(
    window: isize,
    pending: Arc<Mutex<Option<Vec<GpuPreviewTile>>>>,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
    stop: Arc<AtomicBool>,
    ready: &std::sync::mpsc::Sender<std::result::Result<(), String>>,
    feed: Option<GpuPreviewFeed>,
    media: Option<GpuMediaControl>,
) -> Result<()> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let (device, direct) = if media.is_some() {
        create_video_device()?
    } else {
        super::session::create_capture_device()?
    };
    let dxgi: IDXGIDevice = device.cast()?;
    let composition: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi) }?;
    let factory: IDXGIFactory2 = unsafe { dxgi.GetAdapter()?.GetParent() }?;
    let renderer = Arc::new(Renderer {
        context: unsafe { device.GetImmediateContext() }?,
        device,
        direct,
        composition,
        factory,
    });
    let target = unsafe {
        renderer
            .composition
            .CreateTargetForHwnd(HWND(window as *mut _), media.is_none())
    }?;
    let root = unsafe { renderer.composition.CreateVisual() }?;
    unsafe {
        target.SetRoot(&root)?;
        renderer.composition.Commit()?;
    }
    if let Some(media) = media {
        let _ = ready.send(Ok(()));
        return run_media(window, renderer, root, pending, statuses, stop, media);
    }
    if let Some(feed) = feed {
        let _ = ready.send(Ok(()));
        return run_feed(window, renderer, root, pending, statuses, stop, feed);
    }
    let dispatcher = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    }?;
    let mut sources: HashMap<String, Source> = HashMap::new();
    let _ = ready.send(Ok(()));
    let mut last_layout = Instant::now();
    while !stop.load(Ordering::Acquire)
        && unsafe { IsWindow(Some(HWND(window as *mut _))) }.as_bool()
    {
        let update = pending.lock().unwrap().take();
        if let Some(tiles) = update {
            last_layout = Instant::now();
            let wanted = tiles.iter().map(|t| t.id.clone()).collect::<HashSet<_>>();
            sources.retain(|id, _| wanted.contains(id));
            statuses.lock().unwrap().retain(|id, _| wanted.contains(id));
            unsafe {
                root.RemoveAllVisuals()?;
            }
            for tile in tiles {
                if !sources.contains_key(&tile.id) {
                    match source(renderer.clone(), tile.clone(), statuses.clone()) {
                        Ok(source) => {
                            sources.insert(tile.id.clone(), source);
                        }
                        Err(error) => {
                            statuses.lock().unwrap().insert(tile.id.clone(), -1);
                            tracing::warn!("GPU source unavailable: {error:#}");
                            continue;
                        }
                    }
                }
                let state = sources[&tile.id].state.clone();
                let mut state = state.lock().unwrap();
                state.layout(tile)?;
                unsafe {
                    root.AddVisual(&state.container, false, None)?;
                }
            }
            unsafe {
                renderer.composition.Commit()?;
            }
        } else if last_layout.elapsed() > Duration::from_secs(3) && !sources.is_empty() {
            unsafe {
                root.RemoveAllVisuals()?;
                renderer.composition.Commit()?;
            }
            sources.clear();
            statuses.lock().unwrap().clear();
        }
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        // Message-pump idle wait, NOT a frame cadence limiter. FrameArrived
        // drives presentation at native source cadence; no fps timer exists.
        thread::sleep(Duration::from_millis(1));
    }
    unsafe {
        root.RemoveAllVisuals()?;
        renderer.composition.Commit()?;
    }
    sources.clear();
    let _ = dispatcher.ShutdownQueueAsync();
    Ok(())
}
