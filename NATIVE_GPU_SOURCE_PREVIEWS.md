# Native Windows source-picker previews

Windows source-picker previews now use:

`Windows Graphics Capture texture → D3D11 GPU copy → DXGI composition swap chain → DirectComposition visual`

- No application-set FPS timer, per-source-count FPS policy, CPU staging/readback, RGBA pixel IPC or browser canvas painting in this Windows path. Capture updates drive presentation; GPU/DWM/source refresh and hardware throughput remain real limits.
- One native composition host is bound to the trusted main window, above WebView children. This avoids child-HWND mouse interception: source selection still uses existing DOM controls.
- Only visible source IDs and physical-pixel layout/clipping rectangles cross IPC. Geometry follows scroll, resize, DPI and DOM changes; offscreen or popup-covered sources are released. A three-second geometry watchdog clears abandoned surfaces.
- Preserve aspect ratio with GPU composition scaling. Resize capture pools and swap chains when sources resize. Only one frame is retained by each capture pool; a busy swap chain drops presentation rather than waiting for an application FIFO.
- Native Stop, picker teardown and recording start release the composition host and capture sessions. GPU failures show unavailable status rather than silently switching to CPU pixel transfers.
- macOS retains its existing CPU picker path. Subsequent [camera/live native presentation work](NATIVE_GPU_LIVE_PREVIEWS.md) is documented separately.

References: [DirectComposition window layers](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createtargetforhwnd), [DXGI composition swap chains](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgifactory2-createswapchainforcomposition).

Verification: frontend and native dev compilation/startup checked at the user's explicit request; final cleanup/run status recorded below. JavaScript syntax checks pass. Native visual/hardware acceptance is still required: actual display/window surfaces, refresh smoothness, source resize, scrolling/clipping/DPI, popovers, keyboard/mouse selection, minimized/closed/protected windows, graphics-device removal, and repeated teardown/reopen. A successful startup alone does not establish these visual checks.

Final verification: both frontend and native dev builds passed and the app launched. Fixed the WinRT sender-reference type mismatch and a moved UI prop detected by compilation. Removed Windows dead-code warnings from the now macOS-only CPU workers. Stopped the dev session and checked that its app/server processes exited. The dev console emitted a Tauri custom-protocol IPC fallback warning, followed by a Dioxus console-log parser warning for its object argument; this was not a native GPU compilation error, but IPC/visual runtime acceptance remains unverified. Desktop UI Automation did not expose usable controls for visual testing in this session.
