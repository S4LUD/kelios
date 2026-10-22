// Native presentation of latest CPU-produced frames. No pixel IPC/canvas.
fn premultiplied_feed_pixels(pixels:&[u8])->std::borrow::Cow<'_,[u8]>{
    if pixels.chunks_exact(4).all(|p|p[3]==255){return std::borrow::Cow::Borrowed(pixels);}
    let mut output=pixels.to_vec();for p in output.chunks_exact_mut(4){let a=u16::from(p[3]);for c in 0..3{p[c]=((u16::from(p[c])*a+127)/255) as u8;}}
    std::borrow::Cow::Owned(output)
}
#[cfg(test)]mod alpha_feed_tests{
    use super::*;
    #[test]fn premultiplication_is_only_at_presentation_boundary(){assert!(matches!(premultiplied_feed_pixels(&[20,40,60,255]),std::borrow::Cow::Borrowed(_)));assert_eq!(&*premultiplied_feed_pixels(&[20,40,60,128,90,90,90,0]),&[10,20,30,128,0,0,0,0]);}
}
struct FeedTile {
    tile: GpuPreviewTile,
    state: Option<TileState>,
    sequence: Option<u64>,
    format: DXGI_FORMAT,
    preserve_alpha: bool,
    last_frame: Instant,
}

fn make_feed_state(
    renderer: Arc<Renderer>,
    tile: GpuPreviewTile,
    pixels: &GpuPreviewPixels,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
) -> Result<TileState> {
    let format = if pixels.rgba {
        DXGI_FORMAT_R8G8B8A8_UNORM
    } else {
        DXGI_FORMAT_B8G8R8A8_UNORM
    };
    let desc = DXGI_SWAP_CHAIN_DESC1 {
        Width: pixels.width,
        Height: pixels.height,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
        BufferCount: 2,
        Scaling: DXGI_SCALING_STRETCH,
        SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
        AlphaMode: if pixels.preserve_alpha {DXGI_ALPHA_MODE_PREMULTIPLIED}else{DXGI_ALPHA_MODE_IGNORE},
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
    let mut state = TileState {
        renderer,
        swap,
        container,
        image,
        scale,
        clip,
        size: (pixels.width, pixels.height),
        tile: tile.clone(),
        statuses,
    };
    state.layout(tile)?;
    Ok(state)
}

fn run_feed(
    window: isize,
    renderer: Arc<Renderer>,
    root: IDCompositionVisual,
    pending: Arc<Mutex<Option<Vec<GpuPreviewTile>>>>,
    statuses: Arc<Mutex<HashMap<String, i8>>>,
    stop: Arc<AtomicBool>,
    feed: GpuPreviewFeed,
) -> Result<()> {
    let mut tiles: HashMap<String, FeedTile> = HashMap::new();
    let mut last_layout = Instant::now();
    while !stop.load(Ordering::Acquire)
        && unsafe { IsWindow(Some(HWND(window as *mut _))) }.as_bool()
    {
        if let Some(update) = pending.lock().unwrap().take() {
            last_layout = Instant::now();
            let wanted = update.iter().map(|t| t.id.clone()).collect::<HashSet<_>>();
            tiles.retain(|id, _| wanted.contains(id));
            statuses.lock().unwrap().retain(|id, _| wanted.contains(id));
            unsafe {
                root.RemoveAllVisuals()?;
            }
            for tile in update {
                let entry = tiles.entry(tile.id.clone()).or_insert_with(|| FeedTile {
                    tile: tile.clone(),
                    state: None,
                    sequence: None,
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    preserve_alpha:false,
                    last_frame: Instant::now(),
                });
                entry.tile = tile.clone();
                if let Some(state) = entry.state.as_mut() {
                    state.layout(tile)?;
                    unsafe {
                        root.AddVisual(&state.container, false, None)?;
                    }
                }
            }
            unsafe {
                renderer.composition.Commit()?;
            }
        } else if last_layout.elapsed() > Duration::from_secs(3) && !tiles.is_empty() {
            unsafe {
                root.RemoveAllVisuals()?;
                renderer.composition.Commit()?;
            }
            tiles.clear();
            statuses.lock().unwrap().clear();
        }
        for (id, entry) in &mut tiles {
            let Some(pixels) = feed(id) else {
                if let Some(old) = entry.state.take() {
                    unsafe {
                        root.RemoveVisual(&old.container)?;
                        renderer.composition.Commit()?;
                    }
                }
                entry.sequence = None;
                statuses.lock().unwrap().insert(id.clone(), 0);
                continue;
            };
            if entry.sequence == Some(pixels.sequence) {
                if !pixels.retain_idle && entry.last_frame.elapsed() > Duration::from_secs(2) {
                    if let Some(old) = entry.state.take() {
                        unsafe {
                            root.RemoveVisual(&old.container)?;
                            renderer.composition.Commit()?;
                        }
                    }
                    statuses.lock().unwrap().insert(id.clone(), 0);
                }
                continue;
            }
            let expected = u64::from(pixels.width) * u64::from(pixels.height) * 4;
            if pixels.width == 0
                || pixels.height == 0
                || pixels.width > 16384
                || pixels.height > 16384
                || expected != pixels.data.len() as u64
            {
                statuses.lock().unwrap().insert(id.clone(), -1);
                continue;
            }
            let format = if pixels.rgba {
                DXGI_FORMAT_R8G8B8A8_UNORM
            } else {
                DXGI_FORMAT_B8G8R8A8_UNORM
            };
            let recreate = entry
                .state
                .as_ref()
                .is_none_or(|s| s.size != (pixels.width, pixels.height))
                || entry.format != format || entry.preserve_alpha!=pixels.preserve_alpha;
            if recreate {
                if let Some(old) = entry.state.take() {
                    unsafe {
                        root.RemoveVisual(&old.container)?;
                    }
                }
                let state = make_feed_state(
                    renderer.clone(),
                    entry.tile.clone(),
                    &pixels,
                    statuses.clone(),
                )?;
                unsafe {
                    root.AddVisual(&state.container, false, None)?;
                    renderer.composition.Commit()?;
                }
                entry.state = Some(state);
                entry.format = format;
                entry.preserve_alpha=pixels.preserve_alpha;
            }
            let state = entry.state.as_ref().unwrap();
            let upload=if pixels.preserve_alpha {premultiplied_feed_pixels(&pixels.data)}else{std::borrow::Cow::Borrowed(&*pixels.data)};
            unsafe {
                let buffer: ID3D11Texture2D = state.swap.GetBuffer(0)?;
                renderer.context.UpdateSubresource(
                    &buffer,
                    0,
                    None,
                    upload.as_ptr().cast(),
                    pixels.width * 4,
                    0,
                );
                let result = state.swap.Present(0, DXGI_PRESENT_DO_NOT_WAIT);
                if result == DXGI_ERROR_WAS_STILL_DRAWING {
                    continue;
                }
                result.ok()?;
            }
            entry.sequence = Some(pixels.sequence);
            entry.last_frame = Instant::now();
            statuses.lock().unwrap().insert(id.clone(), 1);
        }
        thread::sleep(Duration::from_millis(1));
    }
    unsafe {
        root.RemoveAllVisuals()?;
        renderer.composition.Commit()?;
    }
    Ok(())
}
