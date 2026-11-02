use super::*;
use std::io::Cursor;
use std::sync::OnceLock;
use tracing::{debug, info, warn};
use tract_onnx::prelude::*;

fn build_model() -> TractResult<Arc<TypedRunnableModel>> {
    let mut reader = Cursor::new(MODEL_BYTES);
    tract_onnx::onnx()
        .model_for_read(&mut reader)?
        .with_input_fact(0, f32::fact([1, 3, MODEL_HEIGHT, MODEL_WIDTH]).into())?
        .with_output_fact(0, f32::fact([1, 1, MODEL_HEIGHT, MODEL_WIDTH]).into())?
        .into_optimized()?
        .into_runnable()
}

pub(super) fn shared_model() -> TractResult<Arc<TypedRunnableModel>> {
    static MODEL: OnceLock<Arc<TypedRunnableModel>> = OnceLock::new();
    if let Some(model) = MODEL.get() {
        return Ok(model.clone());
    }
    let model = build_model()?;
    Ok(MODEL.get_or_init(|| model).clone())
}

pub(super) fn run_inference(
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
    let mut feather = super::feather::MaskFeather::default();
    let mut contour = super::contour::ContourSmoother::default();
    let mut recycle = Vec::<Arc<Vec<u8>>>::with_capacity(2);
    let mut smoothed_at = None::<Instant>;
    let mut last_report = Instant::now();
    while !stop.load(Ordering::Acquire) {
        if {let effects=settings.read().unwrap();effects.avatar.is_some() || matches!(effects.background, BackgroundEffect::None)} {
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
        resizer.resize_into(
            contour.smooth(&stabilizer.alpha),
            frame.width,
            frame.height,
            &mut alpha,
        );
        feather.apply_guided(&mut alpha, &frame);
        let finished = Instant::now();
        let old = masks.lock().unwrap().replace(PersonMask {
            alpha: Arc::new(alpha),
            frame,
            updated_at: finished,
        });
        if let Some(old) = old
            && recycle.len() < 2
        {
            recycle.push(old.alpha);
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
