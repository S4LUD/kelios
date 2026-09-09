use std::io::Cursor;

use tract_onnx::prelude::*;

fn main() -> TractResult<()> {
    let bytes = include_bytes!("../models/mediapipe-selfie.onnx");
    let mut reader = Cursor::new(bytes.as_slice());
    let model = tract_onnx::onnx().model_for_read(&mut reader)?;
    println!("input: {:?}", model.input_fact(0)?);
    println!("output: {:?}", model.output_fact(0)?);

    let model = model
        .with_input_fact(0, f32::fact([1, 3, 256, 256]).into())?
        .with_output_fact(0, f32::fact([1, 1, 256, 256]).into())?
        .into_optimized()?
        .into_runnable()?;
    let input = Tensor::from_shape(&[1, 3, 256, 256], &vec![0f32; 3 * 256 * 256])?;
    let started = std::time::Instant::now();
    let output = model.run(tvec!(input.into()))?;
    println!("result: {:?} in {:?}", output[0].shape(), started.elapsed());
    Ok(())
}
