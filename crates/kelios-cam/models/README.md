# MediaPipe Selfie Segmentation model

`mediapipe-selfie.onnx` is the Apache-2.0 `onnx-community/mediapipe_selfie_segmentation`
model, converted from Google's MediaPipe Selfie Segmentation model.

- Model page: https://huggingface.co/onnx-community/mediapipe_selfie_segmentation
- Original model documentation: https://github.com/google-ai-edge/mediapipe/blob/master/docs/solutions/selfie_segmentation.md
- Downloaded SHA-256: `3241ac4ad8aa35bdaf33946776db29f7c283a413aa0b0dacb9483594b4531aad`
- Vendored SHA-256: `9edcbccb15d3cbb502442356cd33b099f2618065ec4ce75227c89a86ed41021e`

The vendored graph has its symbolic batch dimensions fixed to one, then ONNX
shape inference was run. Camera inference is always single-frame, and static
dimensions let the pure-Rust runtime optimize the graph. Weights are unchanged.

The model repository declares Apache License 2.0. See `LICENSE-MediaPipe.txt`.
