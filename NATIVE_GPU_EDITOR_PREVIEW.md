# Native Windows editor video presentation

## Current release behavior: browser GPU preview

Repeated user screenshots show that the initial browser video disappears after the native readiness handoff even after layer-order and opaque-canvas corrections. Native `Present()`/bridge status is not evidence that its underlay is visible through the WebView. The native editor startup is therefore gated off with `NATIVE_EDITOR_UNDERLAY_VERIFIED = false`, before changing any window background or creating a native host. The existing WebView GPU video, audio, effects and overlays remain authoritative. Native camera, live recording and source-picker paths are unchanged.

This is a safe rollback of the unverified editor handoff, not a claim that native editor composition is fixed. Do not enable this gate until native first-open/paused-idle/playback/resize/overlay visual acceptance passes on Windows. Offline regressions verify rejected native startup preserves the browser preview across idle heartbeats. No build/dev or hardware visual test was run for this rollback.

## Implemented architecture

`Owned video file → Media Foundation frame server + DXGI device manager → D3D11 texture → DXGI swap chain → DirectComposition below WebView`

This is a hybrid GPU composition design, not a replacement of every editor feature with new native drawing code. The original WebView camera/element tracks, captions, drawings, pointer/ripples, edit handles and WebGL video effects remain above native video. Audio and the existing editor playback controller remain authoritative; the native player is muted and follows their source time and clip speed. This retains the existing feature/export implementation and avoids covering interactive overlays with an above-WebView surface.

- Browser background painting has a bounded hole only at the video stage, leaving the normal UI backdrop and foreground content intact. Both HTML and body backgrounds become transparent only while native presentation is ready. Source video opacity is hidden by CSS without feeding that hidden opacity back into the native renderer.
- Native files are resolved from the active project's owned clip/asset registry, never from browser-supplied filenames/URLs. Revision checks reject stale projects; source time is clamped to the selected clip range. Only control/layout/status metadata crosses IPC, not video pixels.
- Native frame availability (`OnVideoStreamTick`) drives presentation, without an application FPS timer. Preserve `S_FALSE` rather than interpreting it as a new frame. Redraw an already-loaded paused frame when rebuilding a surface; keep redraw pending if presentation is busy.
- Clip/revision bindings and discontinuous seeks wait for current native readiness rather than exposing an old clip's frame. Seek state is respected; native time follows the existing playback clock with bounded resynchronization.
- Video positioning, scale/focus, opacity and rectangular cropping follow the preview's existing CSS geometry. WebGL remains responsible for adjustment effects. Its hidden-video path uses decoded-frame counters rather than relying on visible video frame callbacks.
- Read-only comparison previews, images, unsupported media, missing masking support and native failures retain browser GPU playback instead of leaving an empty preview. Modal/popover and frozen-frame transitions restore browser presentation. macOS remains on the existing renderer.
- Stop, late initialization, source changes and a stale-control watchdog release/pause presentation; editor teardown restores the window background and removes the transparency mask.

References: [Media Engine texture transfer](https://learn.microsoft.com/en-us/windows/win32/api/mfmediaengine/nf-mfmediaengine-imfmediaengine-transfervideoframe), [DirectComposition window layers](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositiondevice-createtargetforhwnd).

## Verification

With explicit user approval, `cargo tauri dev` successfully compiled the final native and frontend integration and launched the app. Windows binding mismatches found by compilation were fixed. The final CSS transparency fix was hot-reloaded. Dev was stopped and its owned app/server processes were confirmed absent.

`node scripts/test-native-editor-bridge.mjs` passed offline opacity-feedback, popup/read-only fallback and teardown checks. JavaScript syntax and whitespace checks passed.

Hardware/visual acceptance remains pending: real native video display and transparency, pause/seeking and clip cuts, audio alignment at all speeds, Smart Zoom/crop/opacity, camera and element tracks, captions/drawings/pointer, all adjustments, fullscreen/DPI/resize, unsupported codecs, driver/device failure and repeated editor teardown/reopen. Compilation and bridge tests are not claims that this visual acceptance has passed or that all hardware will have zero latency.

## Flicker hardening

### Black preview on opening

Follow-up: the browser video was visible until native readiness hid it, but the opaque `editor-preview-canvas` ancestor still covered the native underlay. Native mode now clears that ancestor's background and recreates the authored canvas color in a masked background-only pseudo-element. Its hole uses content coordinates relative to the canvas, preserving padding color and foreground overlays. Browser fallback restores the original inline canvas background simply by removing the native-mode class. Offline checks cover the transparency rule, bounded mask, canvas color and coordinate offsets; real Windows visual acceptance is still pending.

Fixed native visual ordering: `AddVisual(video, true, None)` placed video below the already-added opaque black plate. DirectComposition treats a null reference with `insertAbove=true` as below all siblings. Video now uses the plate as its explicit reference and is inserted above it. See [AddVisual ordering](https://learn.microsoft.com/en-us/windows/win32/api/dcomp/nf-dcomp-idcompositionvisual-addvisual).

Added an offline source-level ordering regression guard. This catches reintroduction of the incorrect call, but does not verify GPU output. No build/dev run was performed for this correction; Windows visual acceptance remains pending.

Reviewed the user's 9-second screen recording and confirmed dark/black preview transitions around 1.9–2.5 seconds. Found two concrete mechanisms: UI readiness-zero responses disabled the native presentation on every temporary warm state, and native drift above 75ms could cause a seek every 100ms.

- Latch the last successfully presented source across same-source warm-up, buffering and seeking; do not clear the native control or background aperture for those states. Genuine source changes, failures, popups, hidden/read-only and frozen-frame transitions still restore browser presentation.
- Revision-only updates do not change the UI's media identity; source/session/clip changes do. Request epochs prevent late replies from reactivating a disabled or changed preview.
- Send an explicit seek-event serial instead of interpreting every clock discrepancy as a seek. Normal playback jitter does not seek. Large drift must persist for two seconds before recovery seeking; paused positioning and explicit seeks retain fine correction with an in-flight/cooldown guard.
- Hold the existing native surface during correction rather than marking every correction as unavailable. Remove source seek listeners on replacement/teardown.

Expanded offline bridge regressions passed for warm-frame retention, buffering/seeks, revision updates, real source changes, native failure fallback, opacity, stale async replies and cleanup. Added native synchronization regression tests (not executed). With explicit approval, one `cargo tauri dev --no-watch` run compiled frontend/native code and launched the app; it was stopped and owned processes were confirmed absent. The input recording was not modified. Actual post-fix GPU playback/visual acceptance remains pending.
