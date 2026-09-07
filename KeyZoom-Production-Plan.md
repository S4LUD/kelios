# KeyZoom — Production Plan

> **Working title:** KeyZoom (placeholder — final name TBD).
> **One-liner:** A lightweight cross-platform screen recorder where *you* control the zoom live: press a user-defined key combo to punch into a smooth, cursor-following focus at a chosen zoom size; release (or toggle off) and the recording returns to the full screen or selected window.

---

## 1. Executive Summary

KeyZoom records the whole screen, a single monitor, or a selected window at full resolution, and lets the creator zoom in live with keyboard combos — each combo mapped to a configurable zoom size (e.g. `F6` = 1.5×, `F7` = 2.5×, `F8` = 4×). The zoom smoothly follows the mouse cursor while active, then eases back out. Output is a standard MP4 that needs no post-production editing to look intentional.

The market gap (validated against Screen Studio, FocuSee, Cursorful, Cap, OBS+plugins, ZoomIt):

| Existing solution | Gap it leaves open |
|---|---|
| OBS + Zoom & Follow / Zoom-to-Mouse plugins | Power-tool setup; one zoom level per config; no polished consumer UX |
| Screen Studio / FocuSee / Cursorful / Cap | Zoom is *automatic* (inferred from clicks), not *live-controlled*; no key combos |
| ZoomIt / Windows Magnifier | Magnifies the real desktop; a presentation aid, not a recording feature |
| Camtasia / ScreenFlow | Zoom added in post-production editing; different workflow entirely |

**KeyZoom's differentiators:** (1) arbitrary user-chosen hotkey combos, (2) multiple combos → multiple zoom sizes, (3) live control vs. click-inference, (4) engineered to run well on low-end hardware (the "slowest device" guarantee), (5) cross-platform.

---

## 2. Product Specification

### 2.1 Target users

| Persona | Need |
|---|---|
| Tutorial / course creators | Polished walkthroughs without editing afterward |
| Developer educators | Zoom into IDE regions while narrating; keyboard-driven workflow |
| Support / SOP writers | Record precise procedures; highlight exact UI elements |
| Anyone on modest hardware | Records without lagging the machine they're demonstrating on |

### 2.2 Feature set

**MVP (v0.x — the recording core)**

- Record: full desktop (all monitors composited or per-monitor), selected monitor, selected window.
- Live zoom engine:
  - User-defined global hotkey combos (recorded in a hotkey-capture widget), each mapped to a zoom preset (1.25×–5×, custom values allowed).
  - **Toggle mode** (press to zoom in, press again to zoom out) and **hold mode** (zoom while combo held).
  - Smooth ease-in/out transition (target ≤ 300 ms, curve configurable: cubic / spring).
  - Cursor-follow while zoomed: configurable smoothing strength and dead-zone radius; "snap to center" option.
  - Focus point locked to cursor at zoom-start by default; "center of screen" fallback when cursor is idle.
- Audio: microphone + system audio, captured to separate tracks in one file (muxed, both editable later).
- Output: MP4 (H.264 baseline quality tiers: Small / Balanced / High), 24/30/60 fps selectable, resolution = source.
- Crash-safe recording: stream to MKV, remux to MP4 on stop (no lost footage on crash).
- Settings UI: hotkey recorder, zoom presets, source picker, fps/quality, output folder, filename template.
- First-run onboarding: platform permission flows (macOS screen-recording + mic; Windows none; Linux portal auth).

**v1.0 (polish + parity)**

- Click auto-zoom (opt-in, Screen-Studio-style) *in addition to* hotkeys.
- Keystroke & click visualizer overlay (shows what you pressed — natural companion feature).
- WebM (VP9) and AV1 (hardware where available) output options.
- Region recording (fixed rectangle).
- Tray/manifest quick controls; pause/resume hotkey.
- Headless CLI mode (`keyzoom record --preset demo`) — same engine, scriptable.

**v1.x+ (roadmap, explicitly out of MVP scope)**

- Editor-lite: trim start/end, re-time or re-size zoom moments after recording (requires storing zoom-event track alongside video — design the event log in MVP so this stays possible).
- Webcam PiP overlay.
- Zoom-pan export presets for social (vertical crop follow).
- Plugin API for custom transitions.

### 2.3 Non-goals

- Full timeline video editor (competing with Camtasia is out of scope).
- Cloud hosting/streaming.
- Mobile.

---

## 3. Technical Architecture

### 3.1 Stack decision

**Language: Rust.** No GC → flat frame timing over hours-long recordings; best-in-class cross-platform bindings for every capture/encode API below; tiny binaries; Tauri UI keeps idle RAM ≈ 60–120 MB vs 250–400 MB for Electron — the deciding factor for the "works on the slowest device" promise.

**UI: Tauri 2** (native OS webview). The UI process never touches video frames — it's settings/control only, so webview overhead cannot affect recording smoothness.

**Core: workspace of Rust crates**, engine fully headless (UI-optional):

```
keyzoom/
├── crates/
│   ├── kz-engine/        # pipeline orchestration, no platform deps
│   ├── kz-capture/       # per-OS capture backends behind one trait
│   ├── kz-focus/         # zoom math: easing, follow smoothing, dead zone (pure, unit-tested)
│   ├── kz-encode/        # FFmpeg bindings, hw-encoder detection & fallback chain
│   ├── kz-audio/         # mic + system loopback capture & mixing
│   ├── kz-hotkeys/       # global hotkey + key-state (hold mode) per OS
│   └── kz-app/           # Tauri shell, config, IPC, onboarding
└── cli/                  # headless binary (v1.0)
```

### 3.2 Pipeline (the heart of the product)

Three stages on dedicated threads, connected by bounded channels (drop-oldest policy on backpressure, with a dropped-frame counter):

```
[Capture] → frame(GPU texture) → [Focus transform] → [Encoder] → MKV → remux MP4
    ↑                               ↑
cursor position (250 Hz poll)    hotkey state machine (combo → target zoom preset)
```

Design rules that make weak hardware work:

1. **Zero-copy GPU path.** Frames stay on the GPU from capture through crop/scale into the hardware encoder. The zoom effect is a crop rect + bilinear scale in a `wgpu` shader — sub-millisecond even on integrated graphics.
2. **Hardware encode first.** Detection order: NVENC → QSV → AMF (Windows), VideoToolbox (macOS), VAAPI → V4L2M2M (Linux). Software x264 `ultrafast` fallback automatically caps to 720p30.
3. **Bounded queues, never unbounded growth.** RAM ceiling is fixed by design.
4. **Segments.** MKV target (OBS-proven crash resilience); remux to MP4 at stop via stream copy (instant).

### 3.3 Platform matrix

| Concern | Windows (first) | macOS | Linux |
|---|---|---|---|
| Capture | Windows Graphics Capture (10 1903+); DXGI Duplication fallback | ScreenCaptureKit (12.3+); CGDisplayStream fallback | X11: XShm. Wayland: PipeWire portal |
| Window capture | WGC `CreateForWindow` (build 2004+) | SCK window capture | X11: composite; Wayland: portal stream |
| Cursor position | `GetCursorPos` (trivial) | `CGEvent` tap / NSEvent | X11: `XQueryPointer`. **Wayland: compositor-restricted** — see risks |
| Global hotkeys | `RegisterHotKey` / low-level hook for arbitrary combos | Carbon `RegisterEventHotKey` (no permission); CGEventTap for interception (Accessibility perm.) | X11: `XGrabKey`. Wayland: GlobalShortcuts portal |
| Hold-mode key state | `GetAsyncKeyState` | `CGEventSourceKeyState` | X11 keymap; Wayland: limited to registered shortcuts |
| HW encode | NVENC/QSV/AMF via FFmpeg | VideoToolbox | VAAPI / V4L2M2M |
| Audio | WASAPI loopback + mic | CoreAudio / SCK audio | PipeWire / PulseAudio monitor |
| Packaging | NSIS/MSIX + EV signing | Notarized DMG + Homebrew cask | AppImage / Flatpak / .deb |

**Build order: Windows → macOS → Linux (X11 before Wayland).** Each port reuses 90% of the engine; only `kz-capture`, `kz-hotkeys`, `kz-audio` backends change.

### 3.4 Config schema (versioned, TOML)

```toml
[recording]
source = "window"          # screen | monitor | window | region
fps = 30
quality = "balanced"       # small | balanced | high
format = "mp4"

[zoom]
mode = "toggle"            # toggle | hold
transition_ms = 250
curve = "cubic"            # cubic | spring
follow_smoothing = 0.6     # 0 = lock at start, 1 = glue to cursor
dead_zone_px = 24

[zoom.presets.f6] keys = ["F6"];  scale = 1.5
[zoom.presets.f7] keys = ["F7"];  scale = 2.5
[zoom.presets.f8] keys = ["Shift+F8"]; scale = 4.0

[audio]
microphone = true
system = true
```

The zoom **event log** (timestamp, preset, on/off) is written alongside every recording — this is the seed for the v1.x post-production zoom editor and costs nothing today.

### 3.5 Key crates

`windows` (MS official bindings) · `screencapturekit` · `x11rb` / `pipewire-rs` · `wgpu` (transform shader) · `ffmpeg-next` bindings (or bundled FFmpeg build) · `cpal` (audio) · `global-hotkey` (Tauri team) · `tauri` 2 · `serde`/`toml` · `tracing` (structured logs).

---

## 4. Performance Budget (the "slowest device" contract)

Targets on a **2015-era laptop: 2 cores, integrated GPU, 4 GB RAM**:

| Metric | Budget |
|---|---|
| Idle app RAM (UI open, not recording) | < 120 MB |
| RAM while recording 1080p30 | < 250 MB steady (no growth over 2 h soak) |
| CPU while recording (hw encode available) | < 15% of one core average |
| CPU on software-encode fallback | auto-degrade to 720p30; must remain usable |
| Dropped frames | < 0.1% sustained |
| Zoom transition latency | ≤ 300 ms visual completion |
| Hotkey → visible zoom start | ≤ 100 ms |
| Start-recording → first frame | ≤ 1 s |
| Installer size | < 30 MB |

These budgets are CI-enforced: the soak/bench suite (§7) fails the build on regression.

---

## 5. Milestones & Acceptance Criteria

Solo-dev + AI-assisted cadence; durations are calendar estimates, not guarantees.

### M0 — Feasibility spike (weeks 1–2)
Windows only: WGC capture → wgpu crop/scale → NVENC → MKV file. Hardcoded zoom.
**Done when:** a 5-min 1080p30 recording with 3 live zoom toggles plays smoothly, CPU < 20% single-core, zero dropped frames, and the zoom math (`kz-focus`) is extracted as a pure, unit-tested crate.

### M1 — Windows MVP (weeks 3–8)
Everything in §2.2 MVP on Windows. Settings UI, hotkey recorder, presets, mic+system audio, crash-safe MKV→MP4, installer.
**Done when:** 5 external testers record real tutorials end-to-end with no assistance; budgets in §4 hold on a 2-core test machine; crash-kill test mid-recording preserves all-but-last segment.

### M2 — macOS port (weeks 9–13)
ScreenCaptureKit backend, VideoToolbox encode, notarized DMG, permission onboarding flow, Carbon hotkeys.
**Done when:** feature parity with M1 on macOS 13+ (Intel + Apple Silicon); App Store-style permission UX passes usability check; notarization clean.

### M3 — Linux port (weeks 14–18)
X11 backend first (full feature set incl. cursor-follow zoom), then Wayland portal backend with documented limitations (§8).
**Done when:** GNOME + KDE on X11 at full parity; Wayland best-effort release with a visible capability notice in-app.

### M4 — v1.0 (weeks 19–24)
Click auto-zoom (opt-in), keystroke visualizer, WebM/AV1 output, CLI mode, auto-update pipeline, analytics opt-in, docs site.
**Done when:** public beta for 2 weeks with < 2% crash-session rate, then launch.

---

## 6. Testing Strategy

- **Unit:** all of `kz-focus` (easing, follow lerp, dead zones, multi-monitor coordinate math), config parsing/migration, preset→event-log serialization.
- **Synthetic-frame integration:** a fake capture backend feeds generated frames (moving cursor sprite) through the real pipeline in CI — deterministic assertions on output frames and timing.
- **Soak & resource:** 8 h recording on hardware-encode and software-encode paths; RAM must be flat (heap-profiled); zero unbounded queue growth.
- **Hardware matrix:** NVIDIA/AMD/Intel iGPU (Windows) · Intel/Apple Silicon (macOS) · GNOME/KDE × X11/Wayland (Linux). Weekly scheduled CI runs on the matrix.
- **Chaos:** kill -9 mid-recording; hotkey mashing; unplug mic mid-take; sleep/resume laptop mid-take.
- **Manual UAT:** per-milestone external tester panel (5–8 creators).

---

## 7. Packaging, Distribution & Updates

- **Windows:** NSIS installer + optional MSIX; EV code-signing cert (required to avoid SmartScreen friction for a screen-capture app with low-level hooks).
- **macOS:** Developer ID + notarization; DMG + Homebrew cask; hardened runtime entitlements for screen capture.
- **Linux:** AppImage (primary), Flatpak (Flathub), .deb.
- **Updates:** Tauri updater with signed manifests from day one (don't bolt on later).
- **Telemetry:** strictly opt-in, anonymous, local-first: recording success/failure, encoder fallbacks, dropped-frame histograms. Crash reports opt-in.
- **Licensing (recommendation):** open-core — engine GPL/AGPL or MIT core with paid **Studio tier** (editor-lite, keystroke visualizer, cloud-free one-time license ~$49). Reference points: Screen Studio $89, FocuSee ~$70, Cap freemium/open-source. *(Decision needed — see §9.)*
- **FFmpeg compliance:** ship LGPL-configured FFmpeg builds (no GPL components) to keep licensing options open.

---

## 8. Risks & Mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| **Wayland cursor position is compositor-restricted** — zoom-follow degrades | Feature gap on modern Linux | X11 first-class; Wayland: use portal cursor metadata embedded in PipeWire streams; GlobalShortcuts portal for combos; show explicit in-app capability notice |
| macOS permission friction (screen + mic + maybe Accessibility) drops onboarding conversion | Funnel loss | Guided permission flow with re-check + deep links to System Settings; test conversion in beta |
| Antivirus false positives on keyboard hooks (Windows) | Support burden, downloads blocked | Signed binaries, submit to AV vendors allowlists, document hook design |
| Screen Studio ships a Windows version with auto-zoom | Competitive pressure | Our wedge is *live key-controlled multi-preset zoom + low-end performance* — both are architectural, not cosmetic |
| HW encoder quirks across drivers (flicker on some QSV/AMF versions) | Broken output on specific rigs | Capability probe + encoder blocklist config + automatic fallback chain; per-encoder smoke test in CI |
| Reserved-key conflicts for global combos (macOS, DE shortcuts) | Combos silently swallowed | Conflict detection in hotkey widget (warn when combo is OS-reserved); require modifier combos by default |
| Zoom events mis-timed by users (irreversible in raw MP4) | Output not "production-ready" for creators | v1.x editor-lite is designed in: the MVP event log keeps post-hoc zoom retiming possible without re-architecting |

---

## 9. Open Questions (decide before M1)

1. **License & monetization:** open-core paid tier vs. one-time purchase vs. free+donations. (Affects crypto/updater/licensing plumbing in M1.)
2. **Default zoom UX:** toggle (recommended default — discoverable) vs. hold.
3. **Name & domain** (KeyZoom is a working title; trademark search needed).
4. **Minimum OS baselines:** Win10 1903+ / macOS 12.3+ / Ubuntu 22.04+-equivalent — confirm and publish.
5. **Click auto-zoom:** ship in v1.0 (parity pressure) or defer to protect the "you control it" positioning?

---

## 10. Success Metrics (post-launch)

- Recording **success rate** ≥ 99% of started sessions produce a playable file.
- D30 retention ≥ 25% of weekly active recorders.
- Median CPU during recording (opt-in telemetry) within budget on hardware ≥ 2015.
- Feature-adoption: ≥ 60% of recordings contain ≥ 1 hotkey zoom (validates the core premise — if creators don't press the keys, the differentiator needs rework).
