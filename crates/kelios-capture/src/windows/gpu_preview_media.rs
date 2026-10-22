// GPU video frame server beneath the WebView's existing effects/overlays.
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_VIDEO_SUPPORT, ID3D11Multithread};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{BSTR, implement};

#[derive(Clone)]
pub struct GpuMediaCommand {
    pub binding: String,
    pub seek_serial:u64,
    pub source: String,
    pub seconds: f64,
    pub end_seconds: f64,
    pub rate: f64,
    pub playing: bool,
    pub opacity: f32,
    pub updated: Instant,
    pub stage: GpuPreviewTile,
}
pub type GpuMediaControl = Arc<Mutex<Option<GpuMediaCommand>>>;
#[implement(IMFMediaEngineNotify)]
struct MediaNotify {
    failed: Arc<AtomicBool>,
}
impl IMFMediaEngineNotify_Impl for MediaNotify_Impl {
    fn EventNotify(&self, event: u32, _param1: usize, _param2: u32) -> windows::core::Result<()> {
        if event == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.failed.store(true, Ordering::Release);
        }
        Ok(())
    }
}
fn create_video_device() -> Result<(ID3D11Device, IDirect3DDevice)> {
    unsafe {
        let mut device = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.context("video device unavailable")?;
        let lock: ID3D11Multithread = device.GetImmediateContext()?.cast()?;
        let _ = lock.SetMultithreadProtected(true);
        let dxgi: IDXGIDevice = device.cast()?;
        Ok((device, CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?))
    }
}
struct MediaRuntime;
fn media_seek_needed(force:bool,playing:bool,error:f64,drift_age:Duration,cooldown:Duration)->bool {
    if cooldown<Duration::from_millis(100){return false;}
    if force||!playing {return error.abs()>0.02;}
    error.abs()>0.5&&drift_age>=Duration::from_secs(2)
}
impl Drop for MediaRuntime {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

#[cfg(test)]
mod media_sync_tests {
    use super::*;
    #[test]
    fn routine_playback_jitter_does_not_trigger_seek_storms() {
        assert!(!media_seek_needed(false,true,0.08,Duration::from_secs(20),Duration::from_secs(3)));
        assert!(!media_seek_needed(false,true,0.6,Duration::from_millis(100),Duration::from_secs(3)));
        assert!(media_seek_needed(false,true,0.6,Duration::from_secs(2),Duration::from_secs(3)));
        assert!(media_seek_needed(true,true,0.08,Duration::ZERO,Duration::from_secs(1)));
        assert!(media_seek_needed(false,false,0.04,Duration::ZERO,Duration::from_secs(1)));
        assert!(!media_seek_needed(true,true,4.0,Duration::ZERO,Duration::from_millis(50)));
    }
}
struct Engine(IMFMediaEngine);
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.Shutdown();
        }
    }
}

fn run_media(
    window: isize,
    renderer: Arc<Renderer>,
    root: IDCompositionVisual,
    pending: Arc<Mutex<Option<Vec<GpuPreviewTile>>>>,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
    stop: Arc<AtomicBool>,
    control: GpuMediaControl,
) -> Result<()> {
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    let _runtime = MediaRuntime;
    let failed = Arc::new(AtomicBool::new(false));
    let engine = unsafe {
        let mut manager = None;
        let mut reset = 0;
        MFCreateDXGIDeviceManager(&mut reset, &mut manager)?;
        let manager = manager.context("video device manager unavailable")?;
        manager.ResetDevice(&renderer.device, reset)?;
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.context("video attributes unavailable")?;
        let notify: IMFMediaEngineNotify = MediaNotify {
            failed: failed.clone(),
        }
        .into();
        attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &manager)?;
        attrs.SetUINT32(
            &MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
            DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32,
        )?;
        let factory: IMFMediaEngineClassFactory =
            CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
        let engine = factory.CreateInstance(MF_MEDIA_ENGINE_REAL_TIME_MODE.0 as u32, &attrs)?;
        engine.SetMuted(true)?;
        engine.SetPreload(MF_MEDIA_ENGINE_PRELOAD_AUTOMATIC)?;
        Engine(engine)
    };
    let opacity = unsafe { renderer.composition.CreateEffectGroup() }?;
    let mut path = String::new();
    let mut binding = String::new();
    let mut tile = None::<GpuPreviewTile>;
    let mut video = None::<TileState>;
    let mut background = None::<TileState>;
    let mut last_playing = false;
    let mut last_rate = 1.0;
    let mut last_tick = None;
    let mut redraw_pending = false;
    let mut last_opacity = -1.0;
    let mut active = false;
    let mut last_seek = Instant::now() - Duration::from_secs(1);
    let mut last_seek_serial=None;
    let mut force_seek=false;
    let mut drift_started=None::<Instant>;
    loop {
        if stop.load(Ordering::Acquire)
            || !unsafe { IsWindow(Some(HWND(window as *mut _))) }.as_bool()
        {
            break;
        }
        if let Some(layout) = pending.lock().unwrap().take() {
            tile = layout.into_iter().next();
        }
        let command = control.lock().unwrap().clone();
        let Some((command, geometry)) = command
            .zip(tile.clone())
            .filter(|(c, _)| c.updated.elapsed() < Duration::from_secs(3))
        else {
            if active {
                unsafe {
                    engine.0.Pause()?;
                    root.RemoveAllVisuals()?;
                    renderer.composition.Commit()?;
                }
                active = false;
                video = None;
                background = None;
            }
            statuses.lock().unwrap().insert("editor".into(), 0);
            thread::sleep(Duration::from_millis(2));
            continue;
        };
        if path != command.source {
            path = command.source.clone();
            failed.store(false, Ordering::Release);
            unsafe {
                engine.0.SetSource(&BSTR::from(path.as_str()))?;
                engine.0.Load()?;
                root.RemoveAllVisuals()?;
                renderer.composition.Commit()?;
            }
            video = None;
            background = None;
            last_tick = None;
            last_playing = false;
            last_rate = 1.0;
            active = false;
            statuses.lock().unwrap().insert("editor".into(), 0);
        }
        if binding != command.binding {
            binding = command.binding.clone();
            last_tick = None;
            redraw_pending = true;
            statuses.lock().unwrap().insert("editor".into(), 0);
            force_seek=true;drift_started=None;
        }
        if last_seek_serial!=Some(command.seek_serial){last_seek_serial=Some(command.seek_serial);force_seek=true;}
        if failed.load(Ordering::Acquire) {
            statuses.lock().unwrap().insert("editor".into(), -1);
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        unsafe {
            if engine.0.GetReadyState() < 2 {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            let target = (command.seconds
                + if command.playing {
                    command.updated.elapsed().as_secs_f64() * command.rate
                } else {
                    0.0
                })
            .min(command.end_seconds);
            let error=engine.0.GetCurrentTime()-target;
            if command.playing&&error.abs()>0.5 {drift_started.get_or_insert_with(Instant::now);}else{drift_started=None;}
            if force_seek&&error.abs()<=0.02{force_seek=false;}
            if !engine.0.IsSeeking().as_bool() && media_seek_needed(force_seek,command.playing,error,
                drift_started.map_or(Duration::ZERO,|t|t.elapsed()),last_seek.elapsed()) {
                engine.0.SetCurrentTime(target)?;
                last_seek = Instant::now();
                last_tick = None;
                force_seek=false;drift_started=None;redraw_pending=true;
            }
            if command.rate != last_rate {
                engine.0.SetPlaybackRate(command.rate)?;
                last_rate = command.rate;
            }
            if command.playing != last_playing || !active {
                if command.playing {
                    engine.0.Play()?;
                } else {
                    engine.0.Pause()?;
                }
                last_playing = command.playing;
            }
            if engine.0.IsSeeking().as_bool() {
                active = true;
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let mut width = 0;
            let mut height = 0;
            engine
                .0
                .GetNativeVideoSize(Some(&mut width), Some(&mut height))?;
            if width == 0 || height == 0 {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            let mut changed = false;
            if video.as_ref().is_none_or(|v| v.size != (width, height)) {
                let pixels = GpuPreviewPixels {
                    data: Arc::from([]),
                    width,
                    height,
                    sequence: 0,
                    rgba: false,
                    preserve_alpha:false,
                    retain_idle: true,
                };
                video = Some(make_feed_state(
                    renderer.clone(),
                    geometry.clone(),
                    &pixels,
                    statuses.clone(),
                )?);
                video.as_ref().unwrap().container.SetEffect(&opacity)?;
                let black = GpuPreviewPixels {
                    data: Arc::from([0u8, 0, 0, 255]),
                    width: 1,
                    height: 1,
                    sequence: 0,
                    rgba: false,
                    preserve_alpha:false,
                    retain_idle: true,
                };
                let mut stage = command.stage.clone();
                stage.cover = true;
                let plate = make_feed_state(renderer.clone(), stage, &black, statuses.clone())?;
                let texture: ID3D11Texture2D = plate.swap.GetBuffer(0)?;
                renderer.context.UpdateSubresource(
                    &texture,
                    0,
                    None,
                    black.data.as_ptr().cast(),
                    4,
                    0,
                );
                plate.swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT).ok()?;
                root.RemoveAllVisuals()?;
                root.AddVisual(&plate.container, false, None)?;
                // With a null reference, insertAbove=true means below ALL siblings.
                // Use an explicit reference so the opaque plate cannot cover video.
                root.AddVisual(
                    &video.as_ref().unwrap().container,
                    true,
                    &plate.container,
                )?;
                background = Some(plate);
                changed = true;
                redraw_pending = true;
            }
            let v = video.as_mut().unwrap();
            if v.tile != geometry {
                v.layout(geometry)?;
                changed = true;
            }
            if let Some(plate) = background.as_mut() {
                let mut stage = command.stage;
                stage.cover = true;
                if plate.tile != stage {
                    plate.layout(stage)?;
                    changed = true;
                }
            }
            if last_opacity != command.opacity {
                opacity.SetOpacity2(command.opacity)?;
                last_opacity = command.opacity;
                changed = true;
            }
            if changed {
                renderer.composition.Commit()?;
            }
            let mut tick = 0;
            // Preserve S_FALSE: the generated Result wrapper hides that
            // successful HRESULT, which would otherwise invent extra ticks.
            let result = (Interface::vtable(&engine.0).OnVideoStreamTick)(
                Interface::as_raw(&engine.0),
                &mut tick,
            );
            if (result.0 == 0 && last_tick != Some(tick)) || (result.0 == 1 && redraw_pending) {
                let texture: ID3D11Texture2D = v.swap.GetBuffer(0)?;
                let output = RECT {
                    left: 0,
                    top: 0,
                    right: width as i32,
                    bottom: height as i32,
                };
                engine.0.TransferVideoFrame(&texture, None, &output, None)?;
                let presented = v.swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT);
                if presented != DXGI_ERROR_WAS_STILL_DRAWING {
                    presented.ok()?;
                    if result.0 == 0 {
                        last_tick = Some(tick);
                    }
                    redraw_pending = false;
                    statuses.lock().unwrap().insert("editor".into(), 1);
                }
            } else if result.0 < 0 {
                result.ok()?;
            }
        }
        active = true;
        thread::sleep(Duration::from_millis(1));
    }
    unsafe {
        root.RemoveAllVisuals()?;
        renderer.composition.Commit()?;
    }
    Ok(())
}
