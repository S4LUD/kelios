# macOS production parity audit

> Update (2026-10-22): application licensing has been retired. Historical licensing findings below no longer apply; feedback now uses `src-tauri/src/app/feedback_identity/store.rs`. AI and feedback secure-store platform work remains relevant.

Audit date: October 20, 2026, Asia/Manila.
Code baseline: `1cadb7f` on `main`, pushed to `origin/main` before this audit.
Windows release reference: `v0.1.0`, targeting `30dbb4a`.
Method: read-only source/configuration review, GitHub workflow history and failed-job logs, and Apple documentation review from a Windows host.

## 1. Decision and scope

**macOS is partially implemented, but is not currently ready to claim Windows feature parity or production readiness.** There are source-level build blockers as well as missing platform implementations. An Apple Silicon/Intel workflow and a notarization script do not establish that the app compiles, installs, captures correctly, or preserves editor behavior on a Mac.

This document is an implementation and acceptance specification, not a claim that the remaining work has been completed. No macOS build, installer execution, permission change, paid provider request, credential migration, or hardware test was performed for this audit. No additional local application build was run. The audit did not alter application behavior or dependencies.

The objective is equivalent user-visible behavior to supported Windows features, with native Mac conventions and the same preservation, privacy, cancellation, and recovery guarantees. It does not require duplicating Windows APIs, matching hardware encoder bitstreams, or reproducing a Windows-only rendering implementation when an equally capable Mac path exists.

Status labels:

- **Confirmed gap:** directly evident from the reviewed source.
- **Implementation present:** relevant code exists; runtime acceptance remains open.
- **Risk / needs verification:** plausible issue without enough evidence to declare it a reproduced defect.
- **Observed CI failure:** recorded GitHub result, not a new local test result.

Priority labels:

- **P0:** prevents building, operating a core feature, or safely delivering the parity candidate.
- **P1:** required for advertised Windows feature parity and reliable daily use.
- **P2:** platform polish, efficiency, or extended qualification; any privacy/data-loss defect discovered here escalates to P0.

An untested shared feature is not marked unsupported merely because it has not been run on macOS. Conversely, shared Rust/JavaScript code and passing Windows tests are not proof that WKWebView, AppKit, CoreAudio, permissions, paths, or packaged resources behave equivalently.

## 2. Executive findings

1. **P0: capture module wiring is inconsistent.** The macOS facade imports refresh/display helpers from `frame`, but their definitions are in `session`; construction also accesses fields private to the sibling `model` module.
2. **P0: microphone runtime controls diverged.** Shared engine code calls `Mixer::set_mic_enabled`; the macOS mixer does not implement it.
3. **P0: packaged FFmpeg cannot satisfy current editor commands.** The Mac recipe intentionally disables most components, while editor export unconditionally requests `libx264` and many absent filters/input capabilities.
4. **P1: typing/caret recording is absent on macOS.** Activity timestamps remain zero and caret geometry is always absent. Existing Windows Smart/Typing behavior cannot be reproduced from new Mac recordings.
5. **P1: offline speech and voice execution is Windows-specific.** Runtime names, archives, and required-file checks use `.exe`/`.dll`; the Mac workflow does not prepare Mac packs.
6. **P1: AI credentials and licensing persistence do not have Mac secure-store implementations.** Non-Windows branches return errors rather than using Keychain.
7. **P1: audio cleanup, microphone testing, annotations, and native previews have concrete platform differences.** They need explicit parity work, not just a compile check.
8. **P0 delivery: the observed Mac workflow failed its dependency audit and skipped the Mac builds.** Eleven vulnerabilities were reported by that run. Their reachability and fixes require review; the log alone does not prove eleven exploitable app vulnerabilities.
9. **P1 privacy: capture exclusion needs end-to-end validation and capture-pipeline support.** The Mac implementation sets an AppKit sharing property and returns success; that is not proof that every recording mechanism excludes the windows.

## 3. What is already present

- Platform-specific capture, camera, microphone/system-audio, and global zoom-hotkey modules exist.
- Display and region recording use CoreGraphics; selected-window capture uses `xcap`.
- Camera capture uses AVFoundation through `nokhwa`, with RGBA-to-BGRA conversion and common background-processing code.
- System audio uses ScreenCaptureKit; microphone capture uses CPAL/CoreAudio.
- The recording transform selects the wgpu Metal backend on macOS.
- Project schema, timeline/edit operations, canvas layout, filter definitions, transitions, framing math, and most editor UI are shared.
- A CPU/JPEG source-preview fallback exists for non-Windows hosts.
- Native window configuration covers Mac transparency and countdown window levels.
- macOS bundle configuration declares macOS 13.0 minimum, hardened runtime, camera/microphone descriptions, and camera/audio-input entitlements.
- A manual two-architecture workflow builds a platform FFmpeg, runs tests, and intends to sign/notarize/staple a DMG.
- The bundle verifier checks code signing, app identifier, executable presence, FFmpeg dynamic dependencies, and VideoToolbox encoder availability.

These are useful foundations. None should be discarded merely to start the port again.

## 4. Feature parity matrix

| Area | Current Mac evidence | Remaining parity requirement | Priority |
| --- | --- | --- | --- |
| Workspace compilation | Platform modules exist; source-level inconsistencies identified | Compile app, libraries, tests and packaged targets on both architectures | P0 |
| Display recording | CoreGraphics polling implemented | Modern capture backend, permission flow, frame pacing and source-loss qualification | P0/P1 |
| Region recording | Point-to-pixel crop conversion implemented | Retina/mixed-DPI, negative origins, display changes, bounds safety | P1 |
| Window recording | `xcap` path implemented | Window moves/resizes, occlusion/minimization/closure and correct cursor mapping | P1 |
| Screen source picker | CPU/JPEG fallback implemented | Responsive previews without full-resolution work per visible thumbnail | P1 |
| Mouse follow/clicks | Polling and click queue implemented | Press/drag state and cursor-shape parity; timing and coordinate tests | P1 |
| Typing/Smart framing | Keyboard activity remains zero; caret always absent | Privacy-safe key activity plus accessibility geometry and fallback semantics | P1 |
| Zoom transform | Metal backend selected | Hardware performance, readback, failures, image fidelity and thermal tests | P1 |
| Zoom hotkeys | Quartz key-state polling exists | Permission-aware behavior, F-key/Fn handling, conflicts and rebinding | P1 |
| Camera recording | AVFoundation backend exists | Device IDs, formats, disconnection, mirroring, timestamps and recovery | P1 |
| Camera appearance | Common effect pipeline exists | Blur/color/image/filter/enhancement/zoom output parity under load | P1 |
| Camera bubble/windows | AppKit configuration exists | Spaces/fullscreen, displays, focus, dragging, sizing and capture exclusion | P1 |
| Microphone capture | CPAL implementation exists | Compile interface repair, sample-rate quality, startup errors and hot switching | P0/P1 |
| System audio | ScreenCaptureKit audio exists | Source scope, permission handling, stream failure reporting and format validation | P1 |
| Audio mute/gain/pause | Shared engine and Mac mixer present | Match dynamic control interface and avoid stale/offset samples | P0/P1 |
| Standard/Studio cleanup | Mac live RNNoise-style path differs from Windows post-processing | Same supported provider/mode semantics and raw-audio preservation | P1 |
| Microphone test | Explicit Windows-only error on non-Windows | Native capture/playback test with cancellation and meter ownership | P1 |
| Recording encode | VideoToolbox backend probing exists | Capability-correct fallback and codec/color/audio qualification | P1 |
| Video/audio/image import | Shared command paths exist | Expand sidecar capability set; test documented formats and unsupported codecs | P0/P1 |
| Editor preview | Shared browser path; native editor underlay not enabled on Windows either | Qualify WKWebView codecs, seeking, GPU canvas and audio timing | P1 |
| Timeline edits | Shared project/edit code | Mac UI/input, durability and Windows-project compatibility tests | P1 |
| Filters/gallery | Shared lazy loading/caches/skeletons | WKWebView responsiveness, cancellation, rendering and reduced-motion tests | P1 |
| Transitions | Shared preview/export logic | No inserted time, audio trimming, pauses or repeated transition playback | P0/P1 |
| Canvas/reels/framing | Shared layout/export logic | Camera top/bottom, fill/fit, follow, padding and compositing parity | P1 |
| Captions/transcription | Required binaries are Windows executables | Per-architecture Mac speech pack and process execution | P1 |
| Offline voice generation | Windows runtime archive/executable hardcoded | Per-architecture Mac voice pack and runtime verification | P1 |
| Creator cleanup/presets | Shared analysis paths with codec/speech dependencies | Verify all analysis, preview, apply and undo paths with native packs | P1 |
| AI provider credentials | Non-Windows storage returns `SecureStore` | Keychain implementation and denied/locked-store handling | P1 |
| Licensing/paid features | Non-Windows receipt store returns `secure_store` | Keychain-backed durable device/receipt state and Mac labels | P1 |
| Live annotations | Native input worker implemented only for Windows | Mac hit-testing/click-through/input worker with independent lifecycle | P1 |
| Teleprompter/notes/controls | Shared windows exist | Capture privacy and fullscreen/Spaces/focus qualification | P1 |
| Durable project storage | Non-Windows rename and directory sync path exists | APFS, external volumes, app termination and recovery qualification | P1 |
| Distribution | Workflow, signing settings, DMG verifier exist | Repair audit gate, configure signing, validate all helpers and installed app | P0/P1 |
| OS UX/accessibility | Mostly shared UI with some Windows labels | Command shortcuts, accessibility, VoiceOver, keyboard navigation and native menus | P1/P2 |

## 5. Detailed findings and required changes

### MAC-001 — capture module imports and visibility

**Priority:** P0. **Status:** confirmed source-level inconsistencies; compiler diagnostics not collected in this audit.

Evidence:

- `crates/kelios-capture/src/macos.rs` imports `display_for_rect` and `display_refresh_hz` from `frame` and imports `frame::rounded_refresh_hz` for tests.
- Their definitions are in `crates/kelios-capture/src/macos/session.rs`, not `frame.rs`.
- Those helpers are private functions in `session`.
- `macos/session.rs` constructs `CaptureHandle`, including `failure` and `join`.
- `macos/model.rs` declares those two fields private to `model`, unlike the neighboring `pub(super)` fields.

Required work:

- Give each helper one clear owner; correct facade imports and the minimum visibility needed by callers/tests.
- Expose construction through a module-owned constructor, or narrowly adjust field visibility. Do not make all session internals public.
- Compile both library and test configurations; fixing the normal build alone can leave the test-only import broken.
- Check for additional sibling-module privacy/import drift once the first diagnostics are cleared.

Acceptance: both Mac architectures compile `kelios-capture`, its tests, the engine and Tauri app. The refresh/crop tests execute on Mac. No platform bypass, unused stub, or disabled test is accepted as a fix.

### MAC-002 — shared audio interface is missing a Mac method

**Priority:** P0. **Status:** confirmed source-level interface mismatch.

Evidence: `crates/kelios-engine/src/control/audio.rs` calls `mixer.set_mic_enabled(true/false)` without a Windows-only guard. `crates/kelios-audio/src/windows/mixer.rs` defines the method; `crates/kelios-audio/src/macos/dsp.rs` does not.

Required work:

- Implement equivalent enable/disable behavior in the Mac mixer, including queued-frame handling and mute/gain semantics.
- Add a shared interface/contract test so a platform cannot silently fall behind the engine facade again.
- Retain ownership of each microphone thread; disabling one source must not stop system audio or another session.

Acceptance: enable, mute, unmute, disable and re-enable the microphone during recording without compile errors, stale audio bursts, timeline drift, duplicate threads or altered system audio.

### MAC-003 — FFmpeg capability mismatch blocks editor parity

**Priority:** P0. **Status:** confirmed configuration/command mismatch.

Evidence:

- `scripts/prepare-macos-ffmpeg.sh` uses `--disable-everything` and explicitly enables only a narrow recording subset.
- Its listed demuxers are `rawvideo,matroska,pcm_f32le`; listed decoders are `pcm_f32le,rawvideo,wrapped_avframe`; listed encoders are `aac,h264_videotoolbox`.
- Its enabled filters are `color,scale,pad,apad,aresample,aformat,format`.
- `crates/kelios-encode/src/editor_export.rs` requests `libx264`, preset, CRF and x264-specific parameters whenever video cannot be stream-copied.
- `editor_analysis.rs` also contains a `libx264` encode path.
- Export graphs use operations including `trim`, `setpts`, `fps`, `overlay`, `concat`, `crop`, `geq`, `loop`, `setsar` and `colorchannelmixer`; audio processing uses `atempo` and `atrim`.
- Imported-media and image-overlay paths need more demuxers/decoders than the recording-only recipe declares.

Required work:

1. Generate a complete capability inventory from production command builders, not just one recording smoke test. Include import metadata, thumbnails, waveform extraction, proxy/analysis media, captions audio extraction, every export graph, batch export and social output.
2. Choose an encoder strategy explicitly: include an appropriate software encoder, or make all affected production commands select a tested Mac encoder with native quality options. x264 flags must not be passed to VideoToolbox.
3. Enable all required filters, parsers, demuxers, decoders, muxers, image codecs and audio conversions. Confirm actual runtime capabilities after configure dependencies resolve.
4. Keep capability checks close to packaging and user-facing preflight; return an accurate unsupported-codec message instead of failing late with a generic export error.
5. Render/decode representative outputs with the exact bundled sidecar, not Homebrew/system FFmpeg.

Acceptance: newly recorded media and imported documented formats can be decoded, previewed, analyzed and exported with all supported editor effects. Nontrivial exports must not rely on the narrow stream-copy case. Audio and images must work independently of whether a camera is present.

### MAC-004 — modern screen capture and frame-budget work

**Priority:** P1, escalating to P0 on a supported OS where capture cannot run. **Status:** legacy implementation present; current-OS behavior unqualified.

Evidence: `macos/frame.rs` calls `CGDisplayCreateImage` for every display/region frame and copies pixels through CoreFoundation data. `macos/session.rs` runs a sleep-paced capture loop. Window frames are enumerated/captured through `xcap`. Apple documents `CGDisplayCreateImage` as deprecated and directs modern capture work toward ScreenCaptureKit.

Required work:

- Move continuous display/window capture onto ScreenCaptureKit with explicit frame format, timestamps, dimensions, queue depth and source lifetime.
- Handle dropped/idle/incomplete frames, cancellation, stopping during permission prompts, source closure and asynchronous stream errors.
- Maintain one recording clock across screen, camera, audio and interactions; do not substitute callback arrival time without evaluating timing error.
- Preserve region cropping, resolution selection, Retina conversion, color characteristics and cursor ownership.
- Review direct unsafe FFI assumptions: image pixel format, stride, data lengths, ownership and integer/bounds handling.
- Do not infer that every CoreGraphics call fails on every recent OS from deprecation alone; record actual OS/build evidence.

Acceptance: display/window/region recordings run at intended project rates without unbounded queues or progressive lag. Source loss produces a useful error and recoverable media, not a hang or a silent corrupt file.

### MAC-005 — typing and caret activity collection is missing

**Priority:** P1. **Status:** confirmed missing collector.

Evidence: `macos/session.rs` creates `keyboard_activity_ms` at zero and does not connect a keyboard collector. `macos/frame.rs` sets `typing_focus: None`. `macos/model.rs` explicitly reserves those fields for future Mac collection. Accessibility/caret collectors found in this review are Windows-specific.

Required work:

- Collect activity timestamps without recording typed text, passwords, clipboard content or key sequences.
- Use an appropriate permission-aware Mac event mechanism for activity; key activity alone does not provide caret geometry.
- Read accessibility geometry when an app supports it. Translate desktop points to captured-source pixels for the correct display, region or window.
- Track focused element/app identity, selection changes, stale geometry, source changes, wraps, scrolling and click/reversal boundaries.
- Retain a clear confidence/source distinction between measured caret, repaired/interpolated geometry and pointer fallback.
- Reuse shared framing repair/interpolation logic; do not create a second motion implementation that breaks Windows smoothing.
- Unsupported secure/custom controls must degrade honestly and must not be reported as measured caret support.

Acceptance: continuous typing, wrapping, left/right reversals, scrolling, switching fields and moving windows follow correctly at 1x and 3x. No repeated dead-zone restart, backward pull, flicker, stepped motion or oscillation. Mouse follow remains unchanged. Permission denial leaves recording usable and explains the reduced capability.

### MAC-006 — mouse/drag/cursor behavior is incomplete

**Priority:** P1. **Status:** confirmed state gap plus unqualified geometry.

Evidence: the Mac cursor thread polls button state and emits click events, but writes `primary_down: false` into every `CursorSample`. It selects Arrow/Grabbing/Pencil/Hidden; it does not collect native Hand/IBeam shape despite those enum variants existing.

Required work:

- Populate actual primary-button state consistently with click events and dragging.
- Qualify cursor-shape behavior, hiding, scaling, position freshness and interaction with capture's own cursor inclusion.
- Decide how window movement/resizing updates bounds and pixel transforms during an active session.
- Verify input permissions and hotkey conflicts rather than silently treating missing input as inactivity.

Acceptance: clicks, drag selection, text selection, pointer overlays and mouse framing agree with source movement; no duplicate cursor is recorded. Mixed-DPI and negative-origin displays produce correct positions.

### MAC-007 — privacy and capture-exclusion guarantee needs a pipeline design

**Priority:** P1, P0 if private overlays leak. **Status:** implementation exists; guarantee not demonstrated.

Evidence: `src-tauri/src/app/windows/bubble_window.rs` implements Mac exclusion using `NSWindow::setSharingType` and returns `true` after setting it. The recording code also includes CoreGraphics/`xcap` paths; system-audio ScreenCaptureKit creates a filter with no excluded windows. A setter completing does not verify output pixels.

Required work:

- Maintain explicit Kelios window identities and exclusion rules in the recording content filter when the capture mechanism supports them.
- Test controls, camera bubble, countdown, notes, teleprompter, source picker, dialogs and annotation UI separately.
- Distinguish the camera content intentionally composited into a recording from the floating camera preview window that must not be captured again.
- Preserve release capture rules independently of developer visibility switches; use release-mode artifacts for acceptance.
- Describe the scope honestly: Kelios can control its own capture pipeline, not promise that arbitrary third-party recording software cannot capture its UI.

Acceptance: inspect decoded frames while every excluded overlay is visible/moving. No UI leakage, doubled camera or accidental recursion. If required exclusion is unavailable, show the established safe failure behavior rather than claiming protection.

### MAC-008 — speech and voice packs are not Mac-native

**Priority:** P1. **Status:** confirmed Windows-specific runtime selection.

Evidence:

- `src-tauri/src/app/speech/mod.rs` requires and launches `sherpa-onnx-offline.exe`, `sherpa-onnx-vad.exe`, `sherpa-onnx-offline-tts.exe` and requires `onnxruntime.dll`.
- `scripts/local-speech.lock.json` and `scripts/local-voice.lock.json` select Windows x64 runtime archives.
- `src-tauri/build.rs` verifies production speech/voice resources only for the Windows x64 target.
- The Mac workflow does not prepare native speech/voice packs.

Required work:

- Select runtime packs by OS and architecture, with immutable URLs/revisions and hashes.
- Retain shared model assets where compatible, but verify required native executables, `.dylib` dependencies and model inventory separately.
- Resolve executables from packaged resources, set permissions, repair relocatable loader paths, and sign/notarize helper executables and libraries.
- Apply resource-integrity checks on both Mac targets rather than skipping them.
- Preserve bounded process output, cancellation, timeouts, private scratch files, transcription alignment and clean error messages.
- Test automatic captions, speech detection, repeated-phrase cleanup and generated voice after installation on a clean Mac without developer tools or PATH helpers.

Acceptance: all supported offline speech/voice features run offline on both architectures, do not launch a Windows binary, and cancel without orphaned processes or partial project mutations.

### MAC-009 — secure AI credentials and licensing storage are absent

**Priority:** P1. **Status:** confirmed non-Windows failure branches.

Evidence: `src-tauri/src/app/ai/credentials.rs` implements Windows Credential Manager, while non-Windows read/write/remove return `AiError::SecureStore`. `src-tauri/src/app/licensing/store.rs` non-Windows read/write return `secure_store`. Licensing local-state initialization depends on that store. Some UI/error labels still identify a Windows PC or Windows secure storage.

Required work:

- Implement Keychain-backed storage with separate namespaces for API credentials, license/device signing state and any other secrets.
- Handle not-found distinctly from denied/locked/unavailable storage. Do not add a plaintext or WebView/localStorage fallback.
- Preserve zeroization, secret-free diagnostics, bounded payloads, atomic replacement and removal semantics.
- Test identity stability across restarts, app upgrades, signing changes and expected uninstall/reinstall behavior.
- Make device names, secure-store errors and activation UI platform-correct.
- Exercise AI setup, save/read/remove, licensing activation, refresh, offline receipts, revocation and clock checks with synthetic fixtures first. Live service tests require appropriate authorization and should not consume paid requests implicitly.

Acceptance: protected features initialize successfully on a clean Mac; denial produces a truthful error without blocking unrelated manual recording/editing/export or exposing secrets.

### MAC-010 — audio processing and microphone test lack parity

**Priority:** P1. **Status:** confirmed pipeline differences.

Evidence:

- Windows audio dependencies include DeepFilterNet; macOS dependencies do not.
- `macos/dsp.rs` has a live `VoiceProcessor` based on `nnnoiseless`, with Standard/Studio processing.
- Windows raw stem writing in `kelios-engine/src/audio_pipeline.rs` is cfg-gated, as is recorded microphone post-processing in `control/finalization.rs`.
- Shared microphone enable/replace paths request `VoiceProcessing::Off`; preserving Windows's post-processing semantics on Mac requires deliberate integration, not relying on a dormant Mac processor.
- `src-tauri/src/app/commands/microphone_test.rs` returns an explicit Windows-only error for non-Windows.
- The Mac resampler selects input frames by fractional index rather than applying a band-limited resampling filter.

Required work:

- Define and implement the same supported Off/Standard/Studio and suppression-provider semantics on both platforms.
- Preserve independent raw microphone/system stems where Windows features depend on them; never apply microphone cleanup to imported or system audio.
- Implement microphone test capture/playback, processing state, cancellation and restoration of idle meters.
- Improve/qualify resampling for common 44.1/48/96 kHz devices and multi-channel mappings; document mono voice conversion where intentional.
- Verify device changes, Bluetooth profile/rate transitions, permission denial, mute/gain, pauses and long-session drift.

Acceptance: chosen settings change actual recorded output; raw audio survives processing failure; microphone testing matches recording behavior; no unrelated audio is split, shortened, resampled unexpectedly or denoised.

### MAC-011 — stream initialization and runtime failures need propagation

**Priority:** P1. **Status:** confirmed limited reporting, runtime impact unqualified.

Evidence: Mac camera capture returns a spawned thread handle and logs `run_capture` errors inside the thread. Mac microphone/system-audio workers similarly log stream failures; `VoiceProcessingHealth` currently provides no failure information. A successfully spawned thread does not establish that the device/stream opened.

Required work:

- Add startup acknowledgments and bounded startup deadlines for camera/microphone/system streams.
- Distinguish optional source loss from recording-fatal screen/encoder failures.
- Report disconnected devices and denied permissions in recorder controls without killing unrelated sources.
- Ensure stop/join terminates even when camera APIs block or a device disappears. Review retry loops for CPU spinning and prompt response.
- Do not silently select another physical device when a saved explicit selection is unavailable without a clear, agreed UX policy.

Acceptance: selected device success is acknowledged; failures are visible; recordings finalize safely; repeated starts/stops and device replacements do not leak threads, handles or buffers.

### MAC-012 — live annotation input worker is Windows-only

**Priority:** P1. **Status:** confirmed missing native worker.

Evidence: `src-tauri/src/app/windows/annotation_window.rs` implements `start_annotation_input_worker` only inside a Windows cfg block. That worker owns desktop-pointer hit testing, cursor suppression and click-through transitions. The shared overlay starts with cursor events ignored.

Required work:

- Implement the equivalent Mac desktop hit-testing/input ownership, independent of background WebView timer throttling.
- Correctly transition toolbar interaction, drawing and click-through modes without stealing input from unrelated apps.
- Map points/pixels on Retina screens and keep stroke coordinates synchronized with the recording source.
- Preserve annotation export and separate the visible toolbar from intentionally recorded drawings.

Acceptance: toolbar and drawings remain interactive as intended while other apps are focused, input passes through outside active regions, strokes export correctly, and all worker state resets after stop/cancel.

### MAC-013 — preview architecture needs performance qualification

**Priority:** P1/P2. **Status:** fallback present; native paths Windows-only.

Evidence:

- `gpu_source_previews.rs` selects GPU mode on Windows and CPU mode otherwise.
- `source_previews.rs` starts non-Windows capture sessions with requested thumbnail output dimensions.
- The reviewed Mac `spawn_capture` does not apply `CaptureConfig.output_size`; frame capture therefore performs source-sized work before thumbnail encoding.
- Non-Windows preview source-count scheduling reduces requested frame rates to 30/15/8.
- `gpu_live_previews.rs` and `gpu_editor_preview.rs` return Windows-only errors outside Windows.
- The Windows native editor underlay is itself gated as unverified; replacing it on Mac is not a prerequisite if the authoritative browser path meets requirements.

Required work:

- Resize near the capture source or use ScreenCaptureKit output dimensions; avoid a full-resolution stream per thumbnail where possible.
- Keep latest-frame/drop-oldest behavior and cancellation; stop unused source sessions when the picker closes.
- Qualify camera bubble and live preview fallbacks, JPEG/copy costs, Metal transforms and WKWebView media/canvas paths.
- Maintain filter gallery lazy preparation, caches, cancellation, skeletons and source-generation guards.
- Do not introduce an arbitrary FPS cap into Smart framing as a preview optimization.

Acceptance: source picker opens responsively with many windows; editor scrolling and playback remain smooth; no stale preview resurrects after close or source replacement; CPU/memory/thermals remain bounded on supported hardware.

### MAC-014 — permissions and native Mac user experience need completion

**Priority:** P1/P2. **Status:** basic camera/mic declarations exist; full journey unqualified.

Required work:

- Provide state-aware screen/system-audio, camera, microphone and, where applicable, accessibility/input permission guidance.
- Ask only for the capability the user actually invokes; avoid repeatedly prompting an already-authorized app.
- Handle denial, revocation mid-session, restart-needed states and signed-app identity changes.
- Qualify native Command shortcuts, Undo/Redo, editing shortcuts inside text fields, Escape/outside-click dismissal, focus rings, VoiceOver, reduced motion and larger text.
- Verify titlebar traffic lights/drag regions, modal backdrops covering the app header, native file dialogs and save/open behavior.
- Test floating controls/bubble/countdown across Spaces, fullscreen apps, Mission Control, Dock/menu bar, external display changes and mixed scaling.
- Do not assume the source directory named `windows` contains only Windows code: it also contains shared Tauri and Mac branches.

Acceptance: native conventions work without changing Windows shortcuts; denied permissions have actionable errors; overlays never trap focus or render offscreen after display changes.

### MAC-015 — signed distribution and CI do not establish a passing Mac build

**Priority:** P0/P1. **Status:** observed CI failure and unverified signing setup.

Evidence:

- [Observed run 39388197805](https://github.com/S4LUD/kelios/actions/runs/39388197805) was triggered by the older tag workflow and failed in `Audit locked dependencies`; both build and publish stages were skipped.
- Its failed-job log reports 11 vulnerabilities across `ammonia`, `quinn-proto`, `rustls`, and `tract-nnef`, plus other warnings. These counts describe that advisory database/run, not a permanent count or a reachability assessment.
- Current workflow `release-macos.yml` is manual-only, contains the same security prerequisite, and builds Apple Silicon plus Intel signed DMGs. It does not publish GitHub Releases.
- Repository-level secret listing returned no entries in this session. Querying the `production` environment's secrets returned HTTP 404. This does not distinguish an absent environment from access restrictions; signing readiness is unverified, not conclusively absent.
- `verify-macos-bundle.sh` checks the primary executable/FFmpeg/signature and selected encoder availability, not end-to-end application feature parity or every future speech helper.

Required work:

- Review current advisories, update/replace affected dependencies where appropriate, trace direct/transitive/platform reachability and retest. Do not disable the gate simply to call the package production-ready.
- Add ordinary unsigned Mac compile/test coverage independent of signing secrets so platform regressions appear before release preparation.
- Confirm runner architecture/availability and production environment authorization using current GitHub configuration.
- Configure Developer ID signing/notarization credentials and confirm correct identities, entitlements and app identifiers without exposing secret values.
- Sign all bundled native helpers/libraries and verify their architectures and relocatable dependencies; extend the verifier beyond FFmpeg as packs are added.
- Validate DMG installation, quarantine/Gatekeeper, launch without developer tools, offline use, upgrade and retained projects/settings.
- Keep the chosen manual publication behavior unless publishing automation is explicitly requested.

Acceptance: native Mac compile/tests pass for both targets; signed installed artifacts pass Gatekeeper/notarization checks and actual feature tests. Save artifact hashes, OS/hardware and exact commit with the results.

## 6. Shared editor and project requirements: do not regress Windows behavior

These are mandatory acceptance requirements even where no Mac-specific defect has yet been established.

### Timeline, transitions and speed

- Adding/removing/changing transitions must not lengthen the project, shorten an imported audio clip, split an unrelated track or alter an overlay's timing.
- Main video, inserted video, camera, audio, text, drawings, shapes, images and captions retain their intended ownership and source mappings.
- Explicit splitting of an imported audio clip remains supported and independent of transition insertion.
- Transition preview progresses continuously on the timeline clock; no extra pause/timer or repeated transition on seek/replay.
- A None transition is a cut, not an implicit effect. Existing transition durations and new default durations obey the intended project migration behavior.
- Whole-track and clip speed changes remain consistent for media inserted before/after the change. Returning to 1x restores correct mapping rather than compounding a previous conversion.
- Verify clip boundaries at 1x and 3x, after repeated seeks, play/pause, window focus changes and reopening the project.

### Canvas, camera and Smart activity

- Source/16:9/1:1/9:16, fit/fill, manual positions, padding and background color/glass/image patterns render consistently in preview and export.
- Portrait camera-top/camera-bottom composition matches camera availability; camera-free footage uses the intended cropped-video layout.
- Follow Off, Mouse, Typing and Smart remain distinct. Smart Zoom and follow arbitration preserve saved settings and do not silently move an Off frame contrary to the intended UI.
- Imported clips without Kelios interaction metadata retain supported manual behavior; absent metadata must not be fabricated as captured caret positions.
- Camera content zoom changes both preview and recording, independently of bubble dimensions. Mirror and appearance settings must not apply twice.
- Background blur/color/image replacement must not introduce history trails, lagging silhouettes or stale masks when moving quickly; test hair, glasses, hands and shoulders.

### UI, gallery and persistence

- Filter panels open before offscreen samples are prepared, show correctly sized skeletons, use two cards per row, and cancel obsolete work.
- Main/imported track selections retain the same white 2px non-layout-shifting outline and handles, correctly layered above transition buttons.
- Outside-click deselection, speed/filter menus and camera appearance dismissal remain consistent; controls do not accidentally trigger timeline edits.
- Header filename editor is visible, centered, editable and durably saves valid file/project names.
- Renaming, moving and reopening projects works with spaces, Unicode and external volumes; no source file is unexpectedly overwritten or deleted.
- Undo/Redo, stale-revision rejection, multi-step transactions, receipts, cancellation and crash recovery preserve authoritative project state.
- Non-Windows transaction writes already use temporary file creation, file sync, rename and parent-directory sync in `editor_transaction_store/files.rs`; preserve that behavior and test it rather than replacing it blindly.

## 7. Recommended implementation sequence and dependency gates

### Phase A — compile and make Mac failures visible

1. Repair MAC-001 and MAC-002 with narrow changes and shared facade tests.
2. Add unsigned native Apple Silicon and Intel checks independent of signing credentials.
3. Review dependency findings and restore the security job without blanket ignores.
4. Produce an initial inventory of all packaged executables/resources by target.

Exit: both target configurations compile and their tests execute. This is a development milestone, not a feature-parity release.

### Phase B — make import/edit/export functional

1. Replace the recording-only FFmpeg recipe with a reviewed capability-complete build or update commands to supported components.
2. Prove the actual bundled encoder strategy, import decoders, images/audio and all generated graphs.
3. Run decoded-output fixtures for transitions, speeds, overlays, canvas and mixed audio.
4. Qualify the authoritative WKWebView preview and source-preview performance paths.

Exit: a representative multi-track project imports, edits, previews and exports correctly using installed resources.

### Phase C — complete native recording and interaction behavior

1. Implement/qualify ScreenCaptureKit video with exclusion, timing and source loss.
2. Repair pointer state and implement privacy-safe typing/accessibility geometry collection.
3. Complete microphone switching, raw preservation, cleanup modes and microphone testing.
4. Implement Mac annotation input ownership and permission-aware hotkeys.
5. Qualify camera formats, appearance, content zoom, source errors and floating windows.

Exit: recorder behavior, interaction metadata and resulting project/media match the Windows feature contract.

### Phase D — complete feature services and protected state

1. Implement Keychain for AI/licensing without weakening existing protections.
2. Package native speech/voice runtimes for each supported architecture and extend integrity checks/signing.
3. Qualify captions, voice, creator cleanup, license state and consent-limited AI workflows.
4. Complete Mac-native UX/accessibility and settings migration.

Exit: all advertised features have supported native backends; no advertised action relies on a Windows executable or unconditional non-Windows error branch.

### Phase E — qualify installed production artifacts

1. Sign/notarize/staple complete packages including all helpers.
2. Run the full hardware/OS acceptance matrix below against exact artifact hashes.
3. Rerun Windows regression coverage after shared changes.
4. Obtain release-owner acceptance with no unresolved P0/P1 parity defects.

Exit: recorded evidence establishes production parity. Do not substitute source review, CI compilation or old test counts for this evidence.

## 8. Acceptance matrix and evidence required

### Hardware, OS and installation

- [ ] Apple Silicon native build and installed execution.
- [ ] Intel native build and installed execution; Rosetta alone does not qualify Intel packaging.
- [ ] Declared minimum macOS 13.0 and each actively supported newer major version, subject to available hardware/VM limitations explicitly recorded.
- [ ] Clean user profile, existing profile and upgrade from an earlier supported package.
- [ ] Gatekeeper/quarantine launch, offline launch, no Xcode/Homebrew/FFmpeg dependency.
- [ ] Retina internal display, external display, mixed scaling, negative display origin, rotated display and display unplug/reconnect.
- [ ] Sleep/wake, lock/unlock, fullscreen/Spaces and prolonged background operation.
- [ ] Disk full/read-only target, disconnected external recording volume and abnormal process termination.

### Capture and devices

- [ ] Primary/secondary display, selected window and region, at all offered frame rates/resolutions.
- [ ] Resize/move/close/minimize selected window; source disappearance is handled explicitly.
- [ ] Camera-only, screen-only and combined capture; camera top/bottom portrait layouts.
- [ ] Camera full view/content zoom, mirror, formats, disconnect/reconnect and selected-device mismatch.
- [ ] Color/image/blur/filters/enhance under fast person movement without trails or flicker regressions.
- [ ] Mic-only, system-only and mixed capture; independent mute/gain/toggle behavior.
- [ ] Wired/USB/Bluetooth audio devices, 44.1/48/96 kHz inputs where offered, source switching and rate changes.
- [ ] Recording pause/resume and repeated rapid start/stop without offset, stale audio, leaked sessions or unsafe joins.
- [ ] Permission allow/deny/revoke, including screen/system audio separately from mic/camera where OS behavior distinguishes them.

### Interaction and private overlays

- [ ] Mouse movement both directions, continuous reversals, clicks, dragging and pointer shape/scale.
- [ ] Typing in native text controls, browser inputs/contenteditable and Electron/custom editors.
- [ ] Multi-line wraps, selection, scrolling, app/field switch, stale/unsupported caret and secure fields.
- [ ] 1x/3x playback and export; no stutter or regression of the existing Windows caret repair behavior.
- [ ] Hotkeys with Fn/media-key settings and conflicting shortcuts.
- [ ] Annotation draw/interact/pass-through states with another app focused.
- [ ] Every private overlay visible during capture; verify decoded frames rather than only the live preview.
- [ ] Developer visibility controls cannot override production privacy assumptions in acceptance evidence.

### Editor, decode and export

- [ ] Documented input containers/codecs, audio formats and PNG/JPEG/WebP images with Unicode/spaced paths.
- [ ] Unsupported codecs return accurate errors without mutating existing projects.
- [ ] Ten or more splits, multiple different transitions and an independent full-length imported audio track.
- [ ] Transition insertion/removal/None/default-duration migration; duration and audio remain unchanged as required.
- [ ] Repeated seeks across transition boundaries, continuous playback and pause/resume with no double triggering.
- [ ] Whole-track/per-clip speeds before/after import, return to 1x and source-trim correctness.
- [ ] All canvas sizes, fit/fill, backgrounds, image patterns and camera split layouts.
- [ ] Text, shapes, drawings, captions, overlays, filter combinations and correct effect order.
- [ ] Batch/social export, cancellation and retry without damaging completed outputs.
- [ ] Decoded frame content, frame count, duration, audio alignment, crop position and source boundary checks.
- [ ] Windows-created projects opened on Mac and Mac-created projects opened on Windows with supported asset relocation.

### Feature services, storage and accessibility

- [ ] Offline transcription/VAD/alignment, voice generation and creator suggestions with installed native resources.
- [ ] Cancel/time out/close while speech helpers run; no orphaned process or partial project edit.
- [ ] Keychain save/read/delete; locked/denied store; no secrets in logs, files or WebView state.
- [ ] Licensing activation/offline state/revocation/clock change without identity instability.
- [ ] Consent-limited AI context, provider/network failure and disabled-AI manual workflows; authorized live tests only.
- [ ] Save/rename/undo/redo/transaction recovery on APFS and representative supported external filesystems.
- [ ] Large projects, long recordings, repeated gallery open/close and memory stability.
- [ ] Command shortcuts, text-field editing isolation, keyboard navigation, VoiceOver, reduced motion and readable contrast.

### Evidence record for each acceptance run

Record: exact commit; dirty-tree status; app/DMG/helper hashes; target architecture; signing identity/verification result without secrets; OS version/build; hardware/displays/devices; clean/upgrade install state; test fixture hashes; steps; expected/actual result; relevant timing/counter logs; decoded artifact checks; residual limitation; reviewer/date.

Do not record typed text or sensitive screenshots merely to debug caret motion. Geometry/timestamp diagnostics should remain privacy-safe. Capture fixtures and screenshots require appropriate consent.

## 9. Performance and reliability measurements

No new universal FPS, latency or CPU target is invented by this audit. Establish agreed budgets for supported hardware and compare the same representative workloads against the intended product behavior.

Measure at minimum:

- Source picker cold/warm opening, first sample latency and resource cost as source count grows.
- Capture callback cadence, dropped frames, queue depth and end-to-end source-to-preview/recording delay.
- Camera segmentation/blur/zoom latency and source/mask synchronization under movement.
- Typing geometry freshness, activity-to-plan delay and discontinuities during continuous movement.
- Editor frame presentation around clip/transition boundaries, seeks and 3x playback.
- Filter panel opening/scrolling, skeleton lifetime, obsolete-work cancellation and cache reuse.
- Long-session audio/video drift and sample continuity across mute/toggle/pause transitions.
- Export wall time, peak memory, cancellation latency, thermal behavior and decoded correctness.
- Worker/process/file-handle growth across repeated start/stop/open/close cycles.

Use relative performance evidence carefully: faster encoding does not compensate for changed duration, missing effects, lost samples or private overlay leakage.

## 10. Source evidence index

Paths are relative to the repository root at the audited commit. These are starting points, not a claim that every line/file in the application was exhaustively reviewed.

| Evidence area | Files |
| --- | --- |
| Capture facade, imports and FFI | `crates/kelios-capture/src/macos.rs` |
| Capture types/visibility | `crates/kelios-capture/src/macos/model.rs` |
| Capture lifecycle/permissions/refresh helpers | `crates/kelios-capture/src/macos/session.rs` |
| Display/window frames, cursor and crop | `crates/kelios-capture/src/macos/frame.rs`, `sources.rs`, `tests.rs` |
| Global zoom keys | `crates/kelios-hotkeys/src/macos.rs` |
| Camera capture and effect core | `crates/kelios-cam/src/macos.rs`, `background.rs`, `Cargo.toml` |
| Mac audio capture/devices/mixer | `crates/kelios-audio/src/macos/capture.rs`, `devices.rs`, `dsp.rs` |
| Windows audio comparison | `crates/kelios-audio/src/windows/mixer.rs`, `offline.rs`, `deep_filter.rs`, `Cargo.toml` |
| Engine control and finalization | `crates/kelios-engine/src/control/audio.rs`, `control/finalization.rs`, `audio_pipeline.rs`, `session.rs` |
| Metal transform | `crates/kelios-engine/src/transform.rs` |
| FFmpeg build/probes | `scripts/prepare-macos-ffmpeg.sh`, `crates/kelios-encode/src/model.rs`, `ffmpeg.rs` |
| Editor encode and analysis | `crates/kelios-encode/src/editor_export.rs`, `editor_analysis.rs`, `creator_audio.rs` |
| Effects/overlay/export graphs | `crates/kelios-encode/src/editor_export_graph.rs`, `export_graph/` |
| Preview backends | `src-tauri/src/app/media/source_previews.rs`, `gpu_source_previews.rs`, `gpu_live_previews.rs`, `gpu_editor_preview.rs` |
| Window capture privacy | `src-tauri/src/app/windows/bubble_window.rs`, `src-tauri/src/app/support/dev_recording_visibility.rs` |
| Live annotation input | `src-tauri/src/app/windows/annotation_window.rs` |
| Microphone testing | `src-tauri/src/app/commands/microphone_test.rs` |
| Speech/voice execution | `src-tauri/src/app/speech/mod.rs`, `bundle.rs`, `alignment.rs` |
| Runtime selection | `scripts/local-speech.lock.json`, `scripts/local-voice.lock.json`, preparation scripts |
| Production resource checks | `src-tauri/build.rs` |
| AI credential storage | `src-tauri/src/app/ai/credentials.rs` |
| License state | `src-tauri/src/app/licensing/store.rs`, `local_state.rs`, `mod.rs` |
| Durable project transactions | `src-tauri/src/app/commands/editor_transaction_store/files.rs`, `recovery.rs` |
| Mac packaging and permissions | `src-tauri/tauri.conf.json`, `Info.plist`, `entitlements.plist` |
| CI and package verification | `.github/workflows/release-macos.yml`, `scripts/verify-macos-bundle.sh` |

Apple references consulted:

- [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit): supported capture framework design.
- [CGDisplayCreateImage](https://developer.apple.com/documentation/coregraphics/cgdisplaycreateimage): deprecated capture API currently referenced in the backend.
- [NSWindow sharingType](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.property): property used by current Mac exclusion code; output validation still required.
- [AXIsProcessTrustedWithOptions](https://developer.apple.com/documentation/applicationservices/1459186-axisprocesstrustedwithoptions): accessibility trust mechanism relevant to a future caret collector.
- [Keychain services](https://developer.apple.com/documentation/security/keychain-services): native protected-state implementation direction.

Related repository acceptance boundaries: [release checklist](release-checklist.md), [AI privacy](AI_PRIVACY.md), [executable AI tool capabilities](AI_TOOL_CAPABILITIES.md), and [native GPU source preview notes](NATIVE_GPU_SOURCE_PREVIEWS.md). This audit does not reopen or certify the separate FFmpeg distribution review.

## 11. Completion criteria and explicit unknowns

Production parity may be declared only when:

- All confirmed build/interface blockers are repaired and both target builds/tests pass.
- Every advertised Windows feature has a supported Mac implementation or an explicitly accepted product-level exception; hiding a broken button is not full parity.
- Native resources, secure storage, permissions, capture privacy and installed execution are demonstrated.
- The exact packaged FFmpeg and all speech/voice helpers satisfy real command/fixture tests.
- Acceptance matrix results and remaining limitations are recorded against candidate hashes.
- Shared changes pass Windows regressions, especially transitions/audio ownership and continuous caret/mouse follow.
- There are no unresolved release-blocking defects and the release owner accepts the evidence.

Still unknown after this audit: full Mac compiler diagnostics; runtime behavior on each OS/hardware/device; final signing/environment access; advisory exploitability; complete measured performance; and defects outside the sampled source paths. These are evidence gaps to close, not claims that the app already works or that all further issues have been discovered.
