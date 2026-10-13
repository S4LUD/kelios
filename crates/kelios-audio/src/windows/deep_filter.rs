use anyhow::{Context, Result, ensure};
use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use std::cell::RefCell;
use tract_onnx::prelude::Tensor;

pub(super) const FRAME_SIZE: usize = 480;

// Tract inference state is thread-affine. No unsafe Send implementation and
// no Rc-backed mutable state shared across capture/processing threads.
thread_local! { static MODEL: RefCell<Option<DfTract>> = const { RefCell::new(None) }; }

fn fresh_runtime() -> Result<DfTract> {
    let mut runtime = MODEL.with(|cached| -> Result<DfTract> {
        let mut cached = cached.borrow_mut();
        if cached.is_none() {
            *cached = Some(
                DfTract::new(DfParams::default(), &RuntimeParams::default_with_ch(1))
                    .context("DeepFilterNet3 initialization failed")?,
            );
        }
        Ok(cached.as_ref().expect("initialized model").clone())
    })?;
    ensure!(
        runtime.sr == 48_000 && runtime.hop_size == FRAME_SIZE && runtime.ch == 1,
        "DeepFilterNet3 model does not match the recording audio format"
    );
    // Detach the spectrum buffer. Upstream init() is not a complete stream
    // reset: it retains neural state and appends to one lookahead queue. Clone
    // the untouched baseline instead, without invoking init() a second time.
    runtime.spec_buf = Tensor::zero::<f32>(&[1, 1, 1, runtime.n_freqs, 2])?;
    // Private feature scratch is fully overwritten by each frame. Processing
    // remains synchronous on this worker; no other runtime uses it concurrently.
    Ok(runtime)
}

pub(super) struct DeepFilter {
    runtime: DfTract,
}

impl DeepFilter {
    pub(super) fn new() -> Result<Self> {
        Ok(Self {
            runtime: fresh_runtime()?,
        })
    }

    pub(super) fn delay_frames(&self) -> usize {
        self.runtime.fft_size - self.runtime.hop_size
            + self.runtime.lookahead * self.runtime.hop_size
    }

    #[cfg(test)]
    pub(super) fn reset(&mut self) -> Result<()> {
        self.runtime = fresh_runtime()?;
        Ok(())
    }

    pub(super) fn process(&mut self, input: &[f32], output: &mut [f32]) -> Result<f32> {
        let snr = self
            .runtime
            .process(
                ArrayView2::from_shape((1, FRAME_SIZE), input)?,
                ArrayViewMut2::from_shape((1, FRAME_SIZE), output)?,
            )
            .context("DeepFilterNet3 inference failed")?;
        ensure!(
            snr.is_finite() && output.iter().all(|v| v.is_finite()),
            "DeepFilterNet3 produced invalid audio"
        );
        Ok(snr)
    }
}
