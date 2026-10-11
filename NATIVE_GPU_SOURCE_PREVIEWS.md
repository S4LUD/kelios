# Native Windows preview architecture

## Display/window picker

`Windows Graphics Capture texture → D3D11 copy → DXGI composition swap chain → DirectComposition`

Capture updates drive presentation; there is no application-set picker FPS
timer, CPU readback, RGBA pixel IPC or browser canvas painting in this Windows
path. GPU/DWM/source refresh and hardware throughput remain real limits.
Only visible source IDs and physical-pixel geometry/status cross IPC. DOM
controls keep mouse/keyboard ownership; scrolling, clipping, DPI, popovers and
teardown update or release surfaces. The geometry watchdog releases abandoned
hosts; busy presentation skips stale frames instead of building a FIFO.

## Camera and live monitor

Windows camera bubbles and the live monitor use native GPU presentation of
latest CPU-produced frames, without transporting their pixels into browser
canvases. Camera effects/mirroring and recording composition still occur in
existing CPU pipelines: this is not an end-to-end zero-copy GPU system.
Masks, size/format changes, stalled feeds, pause retention, renderer failures
and generation/teardown checks are handled by the native presenter. Full-size
live-monitor snapshots add upload/memory work when monitoring is enabled.

## Recorded/editor playback

Current recorded-video preview uses HTML video GPU playback plus WebGL effects.
The native Media Foundation underlay is implemented but deliberately disabled
by `NATIVE_EDITOR_UNDERLAY_VERIFIED = false` after black/flickering preview
regressions. Do not re-enable it without real Windows hardware acceptance.
Browser fallback must remain visible through warmup, seeks, overlays and errors.

Drawing playback reads the current retimed clip/source range, not mount-time
1x values. Source-clock mapping uses `annotation_source_ticks`; the annotation
JSON is cached rather than refetched for every speed change. Local asset fetch
is allowed by both dev/release CSP without broadening remote network scope.

## Platform and verification boundaries

macOS retains its existing CPU/canvas paths. All media is frame-based at some
stage; native presentation does not guarantee zero latency or unlimited FPS.

Offline bridge, drawing-timing/policy and WebGL lifecycle checks are in
`scripts/test-*.mjs`; native/project/export regressions are in the Rust suites.
They do not establish actual GPU pixel parity, device-loss recovery, audio sync
or smoothness on every machine. Real picker/camera/live/editor acceptance,
fullscreen, clipping, DPI, source loss and repeated teardown remain in the
[active checklist](AI_EDITING_PRODUCTION_PLAN.md).

Release capture exclusion must not be disabled merely to produce test screenshots.

References: [DirectComposition](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createtargetforhwnd),
[DXGI composition swap chains](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgifactory2-createswapchainforcomposition).
