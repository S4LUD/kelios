use super::*;

/// One decoded camera frame, pre-scaled to the PiP output size (BGRA).
#[derive(Debug, Clone)]
pub struct CamFrame {
    /// Immutable BGRA pixels. Cloning a frame is cheap and never copies the
    /// backing pixel buffer.
    pub data: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    /// Monotonically increasing capture sequence for latest-frame consumers.
    pub sequence: u64,
}

/// Capture request: `None` device = first available camera.
#[derive(Debug, Clone)]
pub struct CamRequest {
    pub device_id: Option<String>,
    /// Output width in pixels.
    pub target_width: u32,
    /// PiP output height px. The source is center-cropped to this aspect.
    pub target_height: u32,
    /// Mirror horizontally (front-camera feel).
    pub mirror: bool,
    /// Skip the direct raw path and force decoder-assisted modes
    /// (diagnostics / power-user override; falls back to direct).
    pub prefer_encoded: bool,
}

/// Latest decoded frame (replaced wholesale per frame; engine clones).
pub type CamSlot = Arc<Mutex<Option<CamFrame>>>;

/// Resizes an already-decoded frame with the same aspect-fill bilinear path
/// used by native camera capture. This lets another consumer reuse the live
/// preview without reopening the physical camera.
pub fn resize_bgra_frame(frame: &CamFrame, width: u32, height: u32) -> Option<CamFrame> {
    if frame.width == 0
        || frame.height == 0
        || width == 0
        || height == 0
        || frame.data.len() != (frame.width as usize * frame.height as usize * 4)
    {
        return None;
    }
    if frame.data.chunks_exact(4).any(|p|p[3]!=255){return crate::alpha::resize(frame,width,height);}
    let stride = i32::try_from(frame.width.checked_mul(4)?).ok()?;
    let data = scale_native_bilinear(
        &frame.data,
        NativeFormat::Rgb32,
        frame.width,
        frame.height,
        stride,
        width,
        height,
        false,
    );
    Some(CamFrame {
        data: data.into(),
        width,
        height,
        sequence: frame.sequence,
    })
}

/// Spawns the capture thread. Returns `None` when no usable camera exists
/// (the recording proceeds without PiP); a busy/vanishing camera ends the
/// thread with a warning, never an error.
pub fn spawn_camera_capture(
    request: CamRequest,
    slot: CamSlot,
    stop: Arc<AtomicBool>,
) -> Option<JoinHandle<()>> {
    match std::thread::Builder::new()
        .name("kelios-cam".into())
        .spawn(move || {
            if let Err(err) = run_capture(&request, slot, &stop) {
                warn!("camera capture unavailable: {err:#}");
            }
        }) {
        Ok(join) => Some(join),
        Err(err) => {
            warn!("failed to spawn camera thread: {err}");
            None
        }
    }
}

/// Delivered native format we know how to convert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NativeFormat {
    Rgb32,
    Yuy2,
    Nv12,
}

fn run_capture(request: &CamRequest, slot: CamSlot, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).context("MFStartup failed")?;
    }
    let result = run_capture_inner(request, slot, stop);
    unsafe {
        let _ = MFShutdown();
    }
    result
}

fn run_capture_inner(request: &CamRequest, slot: CamSlot, stop: &AtomicBool) -> Result<()> {
    unsafe {
        let devices = enumerate()?;
        if devices.is_empty() {
            bail!("no video-capture devices found");
        }
        let picked = match request.device_id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => devices
                .iter()
                .find(|d| d.id == id)
                .context("selected camera not found")?,
            None => &devices[0],
        };
        info!("camera: opening {}", picked.name);

        // Re-enumerate activation objects to open the picked device: the
        // friendly list carries IDs only, and activation objects are
        // single-use.
        let activate = find_activation(&picked.id)?;
        let source: IMFMediaSource = activate
            .ActivateObject()
            .context("camera is busy or unavailable")?;
        // NOTE: no ShutdownObject — it would shut down the source itself.
        // Dropping `activate` releases the activator; `source` stays alive.

        // One reader with video processing enabled: direct raw modes
        // pass through untouched while compressed modes decode via the
        // inbox MJPEG/H264 MFTs. (A drop-and-recreate cycle wedges cheap
        // USB drivers, so both paths share this single reader.)
        let reader: IMFSourceReader = processing_reader(&source).context("source reader failed")?;

        // Compare frame rates across raw AND compressed modes. A slow raw
        // mode must not mask a faster MJPEG mode offered by the same camera.
        let cands = collect_candidates(&reader)?;
        let selected = if request.prefer_encoded {
            let encoded = cands
                .iter()
                .copied()
                .filter(|c| !c.direct)
                .collect::<Vec<_>>();
            pick_best(&encoded, false).or_else(|| pick_best(&cands, true))
        } else {
            pick_best(&cands, false)
        }
        .context("camera offers no usable format (RGB32/YUY2/MJPEG/H264)")?;
        if selected.direct {
            reader
                .SetCurrentMediaType(
                    FIRST_VIDEO,
                    None,
                    &native_media_type(&reader, selected.index)?,
                )
                .context("failed to set camera format")?;
            info!(
                "camera: direct {} path",
                if selected.kind_rank == 0 {
                    "rgb32"
                } else {
                    "yuy2"
                }
            );
        } else {
            // Phase 2: decoder path — the processing reader converts to
            // RGB32 transparently (still native Windows components).
            info!("camera: decoder-assisted path (inbox MFT)");
            let req = rgb_request(&selected)?;
            reader
                .SetCurrentMediaType(FIRST_VIDEO, None, &req)
                .context("decoder-assisted format failed")?;
        }
        reader
            .SetStreamSelection(FIRST_VIDEO, true)
            .context("failed to select video stream")?;
        let mut actual = current_format(&reader)?;
        info!(
            "camera live: {} {}x{} ({})",
            picked.name,
            actual.1,
            actual.2,
            if actual.0 == NativeFormat::Rgb32 {
                "rgb32"
            } else {
                "yuy2"
            }
        );

        let dst_w = request.target_width.max(64);
        let dst_h = request.target_height.max(36);
        let mut failures = 0u32;
        let mut reads: u64 = 0;
        // ReadSample must keep draining the driver even if CPU conversion is
        // slower under recording load. One replaceable raw slot, no FIFO.
        let pending = Mutex::new(None::<(Vec<u8>, (NativeFormat, u32, u32, i32), u64)>);
        let conversion_done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let pending_ref = &pending;
            let done_ref = &conversion_done;
            let converter = std::thread::Builder::new()
                .name("kelios-cam-convert".into())
                .spawn_scoped(scope, move || {
                    let mut pushed = 0u64;
                    while !done_ref.load(Ordering::Acquire) && !stop.load(Ordering::Acquire) {
                        let sample = pending_ref.lock().unwrap().take();
                        if let Some((bytes, format, sequence)) = sample {
                            if let Some(frame) =
                                decode_frame(&bytes, format, dst_w, dst_h, request.mirror, sequence)
                            {
                                *slot.lock().unwrap() = Some(frame);
                                pushed += 1;
                            }
                        } else {
                            std::thread::sleep(std::time::Duration::from_millis(2));
                        }
                    }
                    pushed
                })
                .context("could not start camera conversion worker")?;
            let result = (|| -> Result<()> {
                while !stop.load(Ordering::Relaxed) {
                    let mut flags = 0u32;
                    let mut sample: Option<IMFSample> = None;
                    if reader
                        .ReadSample(
                            FIRST_VIDEO,
                            0,
                            None,
                            Some(&mut flags),
                            None,
                            Some(&mut sample as *mut Option<IMFSample>),
                        )
                        .is_err()
                    {
                        failures += 1;
                        if failures > 20 {
                            bail!("camera stopped responding");
                        }
                        continue;
                    }
                    failures = 0;
                    reads += 1;
                    if flags & TYPE_CHANGED != 0 {
                        // Update the format used by future samples, not stale stride.
                        actual = current_format(&reader)?;
                        continue;
                    }
                    let Some(sample) = sample else { continue };
                    let buffer = match sample.ConvertToContiguousBuffer() {
                        Ok(b) => b,
                        Err(_) => continue,
                    };
                    let mut ptr: *mut u8 = std::ptr::null_mut();
                    let mut current = 0u32;
                    if buffer.Lock(&mut ptr, None, Some(&mut current)).is_err() {
                        continue;
                    }
                    let bytes = std::slice::from_raw_parts(ptr, current as usize);
                    let bytes = bytes.to_vec();
                    buffer.Unlock().ok();
                    *pending.lock().unwrap() = Some((bytes, actual, reads));
                }
                Ok(())
            })();
            conversion_done.store(true, Ordering::Release);
            let pushed = converter
                .join()
                .map_err(|_| anyhow::anyhow!("camera converter panicked"))?;
            info!("camera stopped: {reads} samples read, {pushed} frames pushed");
            result
        })
    }
}

/// Finds a fresh activation object for an endpoint ID.
fn find_activation(id: &str) -> Result<IMFActivate> {
    unsafe {
        let mut attrs_opt: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs_opt, 1).context("MFCreateAttributes failed")?;
        let attrs = attrs_opt.context("no attribute store")?;
        attrs
            .SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
            .context("source-type filter failed")?;
        let mut ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut ptr, &mut count).context("MFEnumDeviceSources failed")?;
        if ptr.is_null() {
            bail!("no video-capture devices found");
        }
        let items = std::slice::from_raw_parts(ptr, count as usize);
        let mut found: Option<IMFActivate> = None;
        for activate in items.iter().flatten() {
            let link = get_string(
                activate,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            )
            .unwrap_or_default();
            let friendly =
                get_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default();
            if link == id || friendly == id {
                found = Some(activate.clone());
                break;
            }
        }
        CoTaskMemFree(Some(ptr as *const core::ffi::c_void));
        found.context("selected camera not found")
    }
}
