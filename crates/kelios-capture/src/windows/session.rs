use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn run_capture(
    config: &CaptureConfig,
    epoch: Instant,
    target: CaptureTarget,
    frame_tx: Sender<CapturedFrame>,
    frame_rx: Receiver<CapturedFrame>,
    stop: Arc<AtomicBool>,
    stats: CaptureStats,
    ready_tx: std::sync::mpsc::Sender<Result<(u32, u32, u32)>>,
) -> Result<()> {
    // COM apartment for this thread (S_FALSE if already initialized).
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let (_d3d_device, direct_device) = create_capture_device()?;
    let interop: IGraphicsCaptureItemInterop =
        factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
            .context("failed to get IGraphicsCaptureItemInterop factory")?;
    let item: GraphicsCaptureItem = match &target {
        CaptureTarget::Display { handle, .. } => {
            unsafe { interop.CreateForMonitor(HMONITOR(*handle as *mut std::ffi::c_void)) }
                .context("CreateForMonitor failed")?
        }
        CaptureTarget::Window { handle, .. } => {
            unsafe { interop.CreateForWindow(HWND(*handle as *mut std::ffi::c_void)) }
                .context("CreateForWindow failed")?
        }
        CaptureTarget::Region { display_handle, .. } => {
            unsafe { interop.CreateForMonitor(HMONITOR(*display_handle as *mut std::ffi::c_void)) }
                .context("CreateForMonitor failed")?
        }
        CaptureTarget::PrimaryDisplay => unreachable!("primary target is resolved before capture"),
    };
    let size: SizeInt32 = item.Size().context("failed to query capture item size")?;
    let crop = match &target {
        CaptureTarget::Region {
            display_bounds,
            region,
            ..
        } => Some(CaptureCrop {
            x: (region.x - display_bounds.x).max(0) as u32,
            y: (region.y - display_bounds.y).max(0) as u32,
            width: region.width,
            height: region.height,
        }),
        _ => None,
    };
    let source_w = crop.map_or(size.Width.max(0) as u32, |crop| crop.width);
    let source_h = crop.map_or(size.Height.max(0) as u32, |crop| crop.height);
    debug!("WGC item size: {source_w}x{source_h}");

    // Events are delivered through a dispatcher queue on this thread —
    // the same proven recipe as the windows-capture crate.
    let dispatcher = unsafe {
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    }
    .context("CreateDispatcherQueueController failed")?;

    let frame_pool = Direct3D11CaptureFramePool::Create(
        &direct_device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        size,
    )
    .context("Create frame pool failed")?;
    let session = frame_pool
        .CreateCaptureSession(&item)
        .context("CreateCaptureSession failed")?;
    // Suppress the yellow capture border (Win11+; cosmetic if it fails).
    if let Err(err) = session.SetIsBorderRequired(false) {
        debug!("SetIsBorderRequired(false) unavailable: {err}");
    }
    // Hide the OS cursor from captured frames. The engine composites its
    // own vector cursor that scales crisply with the zoom — leaving the
    // baked cursor in shows a blurry double underneath the overlay.
    // Best-effort like the border flag above.
    if let Err(err) = session.SetIsCursorCaptureEnabled(false) {
        debug!("SetIsCursorCaptureEnabled(false) unavailable: {err}");
    }

    // D3D11 COM objects are not `Send`, but all frame work happens inside
    // WGC FrameArrived callbacks, which the OS serializes on one thread at a
    // time — so confining the state to the callback is sound.
    let context = unsafe { _d3d_device.GetImmediateContext() }.context("no immediate context")?;
    #[allow(clippy::arc_with_non_send_sync)]
    // SAFETY: SendState below confines serialized WGC callbacks.
    let callback_state = SendState(Arc::new(CallbackState {
        device: _d3d_device.clone(),
        direct_device: direct_device.clone(),
        context,
        staging: Mutex::new(None),
        pool_size: Mutex::new((size.Width.max(0) as u32, size.Height.max(0) as u32)),
    }));

    let interval = Duration::from_secs_f64(1.0 / config.fps.max(1) as f64);
    let last_emit = Arc::new(Mutex::new(Instant::now() - interval));
    let handler_state = FrameHandler {
        state: callback_state,
        tx: frame_tx,
        rx: frame_rx,
        stats: stats.clone(),
        last_emit,
        interval,
        epoch,
        crop,
        output_size: config.output_size.unwrap_or((source_w, source_h)),
    };
    let event_handler = windows::Foundation::TypedEventHandler::<
        Direct3D11CaptureFramePool,
        windows::core::IInspectable,
    >::new(move |pool, _args| {
        if let Err(err) = handle_frame_arrived(pool.unwrap(), &handler_state) {
            tracing::warn!("frame handling failed: {err:#}");
        }
        Ok(())
    });
    frame_pool
        .FrameArrived(&event_handler)
        .context("FrameArrived registration failed")?;

    session.StartCapture().context("StartCapture failed")?;
    let thread_id = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    ready_tx.send(Ok((source_w, source_h, thread_id))).ok();
    // The dispatcher delivers FrameArrived on this thread; frame work (copy,
    // pacing, send) happens inside the handler. Pump messages until WM_QUIT
    // (posted by CaptureHandle::stop) or the stop flag.
    let mut msg = MSG::default();
    loop {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        match unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 {
            -1 => bail!("GetMessageW failed in capture pump"),
            0 => break, // WM_QUIT
            _ => unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            },
        }
    }

    if let Ok(closable) = session.cast::<windows::Foundation::IClosable>() {
        let _ = closable.Close();
    }
    if let Ok(closable) = frame_pool.cast::<windows::Foundation::IClosable>() {
        let _ = closable.Close();
    }
    // Best-effort dispatcher shutdown; the controller is dropped with the
    // session teardown.
    let _ = dispatcher.ShutdownQueueAsync();
    info!(
        "capture stopped: {} frames captured, {} dropped",
        stats.captured(),
        stats.dropped()
    );
    Ok(())
}

/// D3D11 objects + staging texture used exclusively inside FrameArrived
/// callbacks. See `run_capture` for the Send-safety argument.
struct CallbackState {
    device: ID3D11Device,
    direct_device: IDirect3DDevice,
    context: ID3D11DeviceContext,
    staging: Mutex<Option<(ID3D11Texture2D, u32, u32)>>,
    pool_size: Mutex<(u32, u32)>,
}

#[allow(dead_code)]
struct SendState(Arc<CallbackState>);
unsafe impl Send for SendState {}
unsafe impl Sync for SendState {}

/// Everything the FrameArrived callback needs; captured by value.
struct FrameHandler {
    state: SendState,
    tx: Sender<CapturedFrame>,
    rx: Receiver<CapturedFrame>,
    stats: CaptureStats,
    last_emit: Arc<Mutex<Instant>>,
    interval: Duration,
    epoch: Instant,
    crop: Option<CaptureCrop>,
    output_size: (u32, u32),
}

#[derive(Debug, Clone, Copy)]
struct CaptureCrop {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

fn handle_frame_arrived(pool: &Direct3D11CaptureFramePool, handler: &FrameHandler) -> Result<()> {
    // Always drain so the pool never lags behind realtime; only copy+emit
    // when the fps pacing window is open.
    let frame = match pool.TryGetNextFrame() {
        Ok(frame) => frame,
        Err(_) => return Ok(()), // no frame queued yet (change-driven delivery)
    };
    let content = match frame.ContentSize() {
        Ok(c) if c.Width > 0 && c.Height > 0 => c,
        _ => return Ok(()),
    };
    {
        let mut last = handler.last_emit.lock().unwrap();
        if last.elapsed() < handler.interval {
            return Ok(());
        }
        let now = Instant::now();
        // Advance from the prior deadline to avoid accumulating callback
        // scheduling jitter. Resync after a long stall instead of catching up.
        if now.duration_since(*last) > handler.interval * 3 {
            *last = now;
        } else {
            *last += handler.interval;
        }
    }

    let frame_width = content.Width as u32;
    let frame_height = content.Height as u32;
    let (mut data, mut width, mut height) = copy_frame(
        &handler.state.0.device,
        &handler.state.0.context,
        &frame,
        frame_width,
        frame_height,
        handler.crop,
        &mut handler.state.0.staging.lock().unwrap(),
    )?;
    drop(frame);

    let new_pool_size = (content.Width as u32, content.Height as u32);
    let mut pool_size = handler.state.0.pool_size.lock().unwrap();
    if *pool_size != new_pool_size {
        pool.Recreate(
            &handler.state.0.direct_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            content,
        )
        .context("could not resize the capture frame pool")?;
        *pool_size = new_pool_size;
    }
    drop(pool_size);

    if (width, height) != handler.output_size {
        data = scale_bgra_letterbox(
            &data,
            width,
            height,
            handler.output_size.0,
            handler.output_size.1,
        )?;
        (width, height) = handler.output_size;
    }

    handler
        .stats
        .frames_captured
        .fetch_add(1, Ordering::Relaxed);
    let ts = handler.epoch.elapsed().as_millis() as u64;
    send_drop_oldest(
        &handler.tx,
        &handler.rx,
        CapturedFrame {
            data,
            width,
            height,
            timestamp_ms: ts,
        },
        &handler.stats.frames_dropped,
    );
    Ok(())
}

/// Copies the frame's content region into a staging texture and reads it back
/// as contiguous BGRA bytes.
fn copy_frame(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    frame: &Direct3D11CaptureFrame,
    width: u32,
    height: u32,
    crop: Option<CaptureCrop>,
    staging: &mut Option<(ID3D11Texture2D, u32, u32)>,
) -> Result<(Vec<u8>, u32, u32)> {
    let surface = frame.Surface().context("frame.Surface failed")?;
    let access: IDirect3DDxgiInterfaceAccess =
        surface.cast().context("cast to interface access")?;
    let texture: ID3D11Texture2D =
        unsafe { access.GetInterface() }.context("GetInterface (frame texture) failed")?;
    let mut texture_desc = D3D11_TEXTURE2D_DESC::default();
    unsafe { texture.GetDesc(&mut texture_desc) };
    let width = width.min(texture_desc.Width);
    let height = height.min(texture_desc.Height);

    let (left, top, output_width, output_height) = match crop {
        Some(crop) => {
            let left = crop.x.min(width.saturating_sub(1));
            let top = crop.y.min(height.saturating_sub(1));
            let output_width = crop.width.min(width.saturating_sub(left));
            let output_height = crop.height.min(height.saturating_sub(top));
            if output_width == 0 || output_height == 0 {
                bail!("selected capture area is outside the current display frame");
            }
            (left, top, output_width, output_height)
        }
        None => (0, 0, width, height),
    };
    let reusable = matches!(staging, Some((_, w, h)) if *w == output_width && *h == output_height);
    if !reusable {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: output_width,
            Height: output_height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: (D3D11_CPU_ACCESS_READ.0) as u32,
            MiscFlags: 0,
        };
        let mut tex = None;
        unsafe {
            device
                .CreateTexture2D(&desc, None, Some(&mut tex))
                .context("CreateTexture2D (staging) failed")?;
        }
        *staging = Some((
            tex.context("no staging texture")?,
            output_width,
            output_height,
        ));
        debug!("staging texture created for {output_width}x{output_height}");
    }
    let (staging_tex, _, _) = staging.as_ref().unwrap();

    let src_box = D3D11_BOX {
        left,
        top,
        front: 0,
        right: left + output_width,
        bottom: top + output_height,
        back: 1,
    };
    unsafe {
        context.CopySubresourceRegion(staging_tex, 0, 0, 0, 0, &texture, 0, Some(&src_box));
    }

    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe { context.Map(staging_tex, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
        .context("Map (staging) failed")?;
    let row_pitch = mapped.RowPitch as usize;
    let mut data = Vec::with_capacity((output_width * output_height * 4) as usize);
    let src = mapped.pData as *const u8;
    for row in 0..output_height as usize {
        let start = row * row_pitch;
        let bytes =
            unsafe { std::slice::from_raw_parts(src.add(start), output_width as usize * 4) };
        data.extend_from_slice(bytes);
    }
    unsafe { context.Unmap(staging_tex, 0) };
    Ok((data, output_width, output_height))
}

/// Bilinear aspect-fit into a stable black canvas. WGC window dimensions can
/// change while recording; encoders require every raw frame to remain the
/// exact dimensions announced at startup.
pub(super) fn scale_bgra_letterbox(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    output_width: u32,
    output_height: u32,
) -> Result<Vec<u8>> {
    let expected = source_width as usize * source_height as usize * 4;
    if source_width == 0
        || source_height == 0
        || output_width == 0
        || output_height == 0
        || source.len() != expected
    {
        bail!("invalid frame dimensions during target resize");
    }
    let scale = (output_width as f64 / source_width as f64)
        .min(output_height as f64 / source_height as f64);
    let scaled_width = ((source_width as f64 * scale).round() as u32).clamp(1, output_width);
    let scaled_height = ((source_height as f64 * scale).round() as u32).clamp(1, output_height);
    let offset_x = (output_width - scaled_width) / 2;
    let offset_y = (output_height - scaled_height) / 2;
    let mut output = vec![0u8; output_width as usize * output_height as usize * 4];
    for y in 0..scaled_height {
        let gy = ((y as f32 + 0.5) * source_height as f32 / scaled_height as f32 - 0.5)
            .clamp(0.0, source_height as f32 - 1.0);
        let y0 = gy.floor() as u32;
        let y1 = (y0 + 1).min(source_height - 1);
        let fy = gy.fract();
        for x in 0..scaled_width {
            let gx = ((x as f32 + 0.5) * source_width as f32 / scaled_width as f32 - 0.5)
                .clamp(0.0, source_width as f32 - 1.0);
            let x0 = gx.floor() as u32;
            let x1 = (x0 + 1).min(source_width - 1);
            let fx = gx.fract();
            let destination = (((y + offset_y) * output_width + x + offset_x) * 4) as usize;
            for channel in 0..4usize {
                let sample = |sx: u32, sy: u32| {
                    source[((sy * source_width + sx) * 4) as usize + channel] as f32
                };
                let a = sample(x0, y0);
                let b = sample(x1, y0);
                let c = sample(x0, y1);
                let d = sample(x1, y1);
                output[destination + channel] =
                    (a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy)
                        .round()
                        .clamp(0.0, 255.0) as u8;
            }
        }
    }
    Ok(output)
}

pub(super) fn create_capture_device() -> Result<(ID3D11Device, IDirect3DDevice)> {
    unsafe {
        let mut device = None;
        let mut context = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
        .context("D3D11CreateDevice failed")?;
        let device = device.context("D3D11CreateDevice returned no device")?;
        let dxgi_device: IDXGIDevice = device.cast().context("cast to IDXGIDevice failed")?;
        let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)
            .context("CreateDirect3D11DeviceFromDXGIDevice failed")?;
        let direct_device: IDirect3DDevice = inspectable
            .cast()
            .context("cast to IDirect3DDevice failed")?;
        Ok((device, direct_device))
    }
}
