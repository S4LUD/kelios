# Camera, live recording and editor GPU preview work

## Implemented on Windows

- Camera bubble and live recording monitor use native DXGI/DirectComposition surfaces instead of transporting binary pixel frames through Tauri into browser canvases. The same trusted auxiliary windows and capture-exclusion policies remain; geometry/status IPC carries no pixel data.
- Native presentation consumes latest immutable frames, uploads only new sequences and never queues a presentation FIFO. Busy presentation drops/skips to the latest source frame. The feed renderer validates dimensions/byte lengths, preserves contain/cover placement and rounded/elliptical camera masks, and handles source size/pixel-format changes.
- Existing camera effects and mirroring remain in their CPU production pipeline. Existing exact-recording composition (including camera, annotations and pointer overlays) remains in the engine. This is **GPU presentation of CPU-produced frames**, not an end-to-end zero-copy GPU capture/effects/encoding pipeline.
- Windows live monitoring no longer has the extra 83ms (~12 FPS) preview-generation throttle. It publishes full-resolution BGRA snapshots at the recording transform's natural cadence; GPU composition handles display scaling. This increases memory/upload work when live monitoring is enabled and needs recording-load acceptance measurements.
- Camera loss removes stale surfaces after two seconds; paused recording monitoring retains the last valid image. Renderer failure is reported, with bounded retry. Start/Stop generations prevent late initialization from reopening a canceled host. Closing/hiding views, geometry abandonment and renderer shutdown release presentations.
- macOS retains its existing CPU/canvas implementation.

## Recorded/editor preview

The editor already uses HTML video playback and GPU WebGL effects, without recording-frame pixel IPC. Improved that existing path to track decoded frames, cancel old frame callbacks on source changes/teardown, cache device texture limits and reuse GPU texture storage instead of reallocating/uploading redundantly.

The editor's [native video presentation path is now implemented](NATIVE_GPU_EDITOR_PREVIEW.md). It sits **beneath** the transparent WebView, retaining the existing GPU effects, overlays, audio and edit controls above it. This is a hybrid compositor, not a claim that every overlay was rewritten natively. Hardware/visual acceptance remains pending.

## Verification

With explicit user approval, `cargo tauri dev` compiled frontend and native code and launched the app. Fixed an included-file doc-comment compilation error caught by that run. JavaScript syntax and whitespace checks passed. Stopped the dev session and confirmed its app/server processes exited.

Hardware/visual acceptance remains pending: camera effects and device switching/disconnection, shape/DPI changes, live preview during recording/pausing, capture exclusion, long-recording FPS/drop/audio-sync/memory measurements, graphics-device recovery, repeated view teardown and editor effects/seeking after frame-callback changes. Build/startup success is not passing those acceptance checks.
