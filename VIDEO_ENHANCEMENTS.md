# Video enhancements

Open the left tools panel and choose **Enhance**. Light, Color, and Texture
form an accordion: opening one closes the others. Controls apply to the primary video track, including media appended
to it. Cursor styling, camera overlays, elements, drawings, captions, and
output background are not color graded by these controls.

Exposure ranges from -2 to +2 EV. Brightness, contrast, saturation, vibrance,
warmth, tint, highlights, and shadows range from -100 to +100. Sharpness,
fade, grain, and vignette range from 0 to 100. Zero is neutral for every
control. Reset each setting with its reset icon, or use Reset all.

The original media is never rewritten. Changes are autosaved in schema 14
project manifests and use normal undo/history. Older projects are upgraded
in memory and default to no enhancements. The preview uses WebGL 2 and the
export uses FFmpeg; both consume the same quantized 17×17×17 RGB lookup
table with trilinear interpolation. Sharpness uses a four-neighbor kernel;
grain is a fixed, normalized texture so paused frames do not change on
unrelated UI interactions; vignette darkens toward the corners. Filters run
before zoom, crop, and overlays. Extreme settings can clip colors, as intended.
Export reuses quantized spatial textures instead of calculating grain/vignette
expressions separately for every pixel of every frame.

GPU/context/CORS failures produce a dismissible error toast, not a claim
that an unfiltered preview matches the export. Such a failure does not erase
saved adjustments or prevent CPU export.

## Verification

Automated checks:

- `cargo test -p kelios-project`: neutral defaults, bounds, independent edits,
  reset, round-trip persistence, and older-project compatibility.
- `cargo test -p kelios-encode`: every control changes actual FFmpeg pixels,
  LUT agreement, flat-region sharpness, and full adjusted export after
  splitting and changing speed without modifying the source file.
- `cargo test -p kelios-ui`: UI regression suite.
- `node scripts/test-video-adjustments.mjs`: neutral bypass, paused-frame
  retention, updating in place, reset, unsupported GPU reporting, and cleanup
  using a mocked runtime. This does NOT compile or validate the GPU shader.
- `dx build --platform web` and `cargo check -p kelios`: frontend/native build.

See [EDITOR_EXPORT_AUDIT.md](EDITOR_EXPORT_AUDIT.md) for export regression and
large-file/long-timeline coverage and the remaining desktop acceptance checks.

Desktop acceptance checks still required (no connected browser was available
for automated live WebView2 testing):

1. Open an old and a new recording; zero settings must retain their appearance.
2. Exercise all sliders while paused and playing; sibling settings and other
   buttons must stay unchanged and usable. Reach the bottom controls by scrolling.
3. Compare the same frame in preview, fullscreen, and exported output,
   including sharpness/grain/vignette, at original and reduced resolutions.
4. Test cuts, primary-track imported images/video, seeking, speed changes,
   reset, history restoration, reopening, and changing projects.
5. Confirm source asset playback and export in both dev and release with the
   supported Windows graphics drivers. Exercise unsupported/context-loss paths.

The implementation and automated tests are complete; live GPU parity and
release acceptance are not claimed as verified by these checks.
