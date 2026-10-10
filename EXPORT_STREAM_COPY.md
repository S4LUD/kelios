# Source-resolution export optimization

Source resolution preserves dimensions. It is not a promise that every export avoids compression, or that its size matches the combined project assets.

## Lossless video-copy path

Original/source-resolution quality can copy H.264 video packets into MP4 without decoding or re-encoding them when all eligibility checks pass:

- Exactly one screen clip covering the complete original video asset, starting at source/timeline zero, with 1× speed and no transition or visual adjustment.
- Source canvas aspect, no padding, neutral video adjustments, no enabled captions/pointer overlay/Auto-Zoom, zoom overrides or drawing overrides.
- No nonempty camera, media, element, annotation or caption tracks. These conservatively require the renderer even if the user has made no edits.
- The selected video matches the export's probed source. Known H.264 codec, unchanged dimensions, matching project/source frame rate and full-source duration within metadata rounding tolerance.

Every other project uses the existing rendering path and quality CRF presets. High and Standard continue to render; this change does not silently remove requested downscaling or change their quality settings.

Both paths share the same audio filter construction: timeline trim, speed, gains, mute, fades, mono-to-stereo handling, delays and mixing. Audio is encoded as AAC, independently of whether video is copied. No output frame-rate, CRF or pixel-format option is applied to copied video. Only explicit video/audio streams are mapped; sidecar JSON and unrelated source streams are not included in the MP4.

## Rendered export detail preservation

High uses CRF 16 and Source resolution uses CRF 14 (previously 20 and 18), both with the slow x264 preset. Standard retains CRF 24 and medium. Rendered video uses `aq-mode=3:deblock=-1,-1` to favor low-contrast screen detail and reduce edge smoothing, without forcing a minimum bitrate or artificially padding the file. Outputs remain compatible H.264/YUV 4:2:0 MP4, not lossless RGB. Recording settings are unchanged.

Screen scaling uses Lanczos with accurate rounding and full chroma interpolation. The post-crop scale is omitted when its dimensions already match; actual scaling, crop, zoom and output-canvas edits remain applied. See [FFmpeg scaling options](https://ffmpeg.org/ffmpeg-scaler.html) and [x264 encoder options](https://ffmpeg.org/ffmpeg-codecs.html#libx264_002c-libx264rgb).

Standalone comparison using a decoded 1920×1080 frame from the user's recording measured SSIM 0.992993 with the previous source-quality encoder configuration and 0.996711 with the new configuration, against the same decoded source frame. This is a single-frame check of encoder settings, not full-project/full-motion visual acceptance. Added Rust regressions for quality values, presets and identity-scale omission; these remain unexecuted. Higher-quality rendered exports may be larger and slower. Existing stream-copy eligibility and audio behavior are unchanged.

Cancellation, source-overwrite protection, temporary output and recoverable publication remain in the existing workflow. Before publication, exports now check container validity plus expected dimensions, duration (allowing frame/container rounding) and audio presence. Cancellation is rechecked after validation. These checks do not establish pixel-perfect visual correctness for every rendered effect.

## Verification performed

- Ran a standalone FFmpeg fixture using copied H.264 video and the shared audio graph structure. SHA-256 of the encoded video payload matched before and after muxing, with a 1.000-second output, 320×180 video and an audio stream. This verifies the FFmpeg command strategy, not the compiled Rust application.
- Added Rust eligibility regressions and an end-to-end export regression comparing encoded video payload hashes with an audio sidecar. These Rust tests have not been executed.
- Rust formatting/parser checks and whitespace checks performed. No application build/dev run performed, respecting the user's preference.

Pending release checks: execute Rust tests and test actual source-resolution copy/render exports, audio edits, cancel, destination replacement and overlays in the Windows app. Native editor presentation remains separately gated off and is unrelated to this export optimization.
