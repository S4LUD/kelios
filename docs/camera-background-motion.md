# Recorder background motion alignment

Color, Blur and Image share a segmentation-based cutout. Previously, their
compositor applied the last inferred silhouette to newer camera pixels. Mask
stabilization could also retain a previous head/shoulder position, especially
against low-contrast surroundings. Plain camera capture did not have this issue.

Background effects now align the last silhouette to the current image using a
bounded backward block matcher. It compares small RGB samples from the mask's
original frame and the current frame, accepts reliable subject motion, and
interpolates the displacement field when resampling alpha. Matching ambiguity
prefers zero displacement. The same alignment is applied to stabilization
history before blending, so hair stabilization does not intentionally hold a
previous pose. New inference results replace the prediction.

Prediction now rejects moving block matches when another displacement outside
the immediate subpixel neighbourhood has an indistinguishable score. Merely
beating the stationary score was insufficient: repeated textures could invent
subject motion and move a contour into the room or chair. Ambiguous moving
matches provide no motion seed; they do not choose an arbitrary search result.
At the camera boundary, alpha sampling extends the nearest known sensor-edge
value instead of assuming the unseen region is background. Zero padding had
cut angular wedges into a torso that continued below the camera frame. This
extension applies only to prediction; fresh segmentation can still clear an
edge immediately.

Confident background/foreground results and substantial changes out of a
confident region take effect on the first inference update, even if motion
matching provides no usable evidence. The old 80 ms loss hold and 180 ms
foreground decay are removed. Uncertain alpha values retain short (40 ms
time-constant) smoothing, including small crossings of 0.5; treating every
crossing as an immediate binary class change caused stationary edge flicker.
Confidently cleared areas do not deliberately retain the previous silhouette.
Uncertain-edge smoothing is not accelerated by raw RGB brightness changes:
sensor noise and auto-exposure previously looked like motion and could bypass
stabilization. Its history is already motion-aligned before blending. Confident
results remain immediate, so this does not restore the old silhouette hold.

A current-frame, RGB-guided 3×3 cleanup removes completely isolated mask speckles
and holes only when all eight surrounding samples oppose the pixel and the image
provides no supporting color edge. Uncertain edges receive a local guided median
blend. The filter preserves real color boundaries, does not close vacated strips,
and does not use previous frames to extend the subject. Uniform confident regions
remain unchanged. This is not object recognition: large model misclassifications
and genuine ambiguous/low-contrast details cannot be reliably corrected by it.

After resizing, the published matte receives a narrow, spatial-only feather
using a separable 5-tap binomial kernel. This blends the silhouette into Color,
Blur and Image backgrounds without blurring camera RGB or fading the person's
interior. The radius scales with camera resolution, with clamped sensor edges
and reused scratch storage. It runs once per inference result, not per camera
frame, adds no temporal hold, and retains no silhouette after a fully cleared
mask. Off bypasses it. This targets a soft portrait-cutout appearance, not an
implementation of Google Meet's processing. It does not fix a segmentation
result that incorrectly removes the whole person.

This does not change camera devices, capture FPS, resolution, audio, or recorder
timing. It does not wait for inference, queue video frames, use a new timer, or
present an older camera image to conceal lag. Off bypasses mask alignment.
Effect changes, mirroring, paused-frame refresh, bounded caches, missing-mask
placeholders and inference-stall handling retain the existing behavior.

The correction is an estimate, not new segmentation. Large/ambiguous motion,
occlusion, very poor contrast and model errors may still produce imperfect
edges until the next inference result. Background removal is not a privacy
guarantee. Desktop appearance still needs visual verification on a real camera.

Synthetic tests cover horizontal/vertical motion in both directions, low-contrast
history, all three backgrounds, unchanged latest camera pixels, Off, mirroring,
new-mask recovery, stationary images, stationary sensor/brightness noise,
half-alpha edge flicker, isolated speckles, preserved color boundaries, vacated
strips, and repeated-frame cache reuse. Regressions also cover
repeated-pattern ambiguity, all four sensor edges and
an upward-moving cropped torso across Color/Blur/Image, including recovery to
a fresh mask. These reproduce algorithmic defects; they do not establish that
every defect in a processed screen recording has the same cause. Existing
tests cover missing/invalid masks and prolonged stalls. An explicit synthetic
benchmark (`cargo test -p kelios-cam camera_mask_motion_timing -- --ignored --nocapture`)
measures processing only; it does not open a camera. On the development machine,
the corrected 720p alignment measured about 7 ms median in a debug-build run. This is
not a guarantee of capture-to-display latency or throughput on other devices.
