# Kelios

Kelios is a local-first desktop screen recorder for creating polished screen
demos and presentations. It records a display or an individual application
window together with microphone audio, system audio, a movable camera bubble,
and cursor-focused zoom effects.

Recordings stay on the computer. Kelios does not require an account or upload
recordings to a hosted service.

## Current Features

- Visual capture-target picker for displays and application windows
- Windows Graphics Capture with cursor rendering and click feedback
- Microphone and Windows system-audio capture with selectable devices
- Local AI microphone noise suppression, automatic leveling, and optional studio voice enhancement
- Optional separate-media projects with synchronized screen, camera, microphone, and system-audio tracks
- Draggable camera preview with circular and rectangular layouts
- Camera resizing and capture-hidden preview controls
- Camera background blur and custom background images without a green screen
- Manual cursor-following zoom presets:
  - `F6` toggles 1.5x zoom
  - `F7` toggles 2.5x zoom
  - `Shift+F8` toggles 4x zoom
- Automatic, 24, 30, and 60 FPS recording modes
- Full-screen skippable recording countdown and synchronized pause/resume
- MP4 and MKV output
- Hardware H.264 encoder detection with a software fallback through FFmpeg
- Direct access to the completed recording and its containing folder

Kelios currently captures an entire browser window, not an individual browser
tab.

## Platform Support

- Windows is the primary, feature-complete target.
- macOS 12.3+ has beta support for display and region recording, cursor/click
  tracking, global zoom shortcuts, FFmpeg output, and VideoToolbox encoding.
- macOS application-window capture, microphone/system audio, camera capture,
  and reliable per-window capture exclusion are still in development.
- Linux is not currently supported.

On first capture, macOS asks for Screen Recording permission. Camera and
microphone usage descriptions and hardened-runtime entitlements are included
in application bundles for the upcoming native media backends.

## Requirements

For local development, install:

- A recent stable Rust toolchain with the `wasm32-unknown-unknown` target
- On Windows: Microsoft C++ Build Tools and WebView2 Runtime
- On macOS: Xcode Command Line Tools and macOS 12.3 or newer
- Tauri CLI 2
- Dioxus CLI 0.7
- FFmpeg available on `PATH`, or set `KELIOS_FFMPEG` to an FFmpeg executable

Add the WebAssembly target with:

```powershell
rustup target add wasm32-unknown-unknown
```

The production build copies FFmpeg into the Tauri bundle as an external
binary. FFmpeg is required when packaging the application.

## Development

Run the desktop application in development mode:

```powershell
cargo tauri dev
```

The Tauri configuration starts the Dioxus development server automatically.

Run the Rust test suite:

```powershell
cargo test --workspace
```

## Production Build

Create the optimized application and platform installer with:

```powershell
cargo tauri build
```

Release builds use link-time optimization and can take several minutes. The
generated executable and installers are written beneath:

```text
target/release/
target/release/bundle/msi/
target/release/bundle/nsis/
target/release/bundle/dmg/
```

## Recordings

Completed recordings are saved to `Kelios Recordings` inside the user's Videos
folder. If that folder is unavailable, Kelios falls back to Documents and then
the current working directory.

MP4 recording uses an intermediate MKV file and remuxes it after recording is
stopped. If MP4 remuxing fails, Kelios preserves the MKV recording rather than
discarding it.

## Architecture

Kelios is a Rust workspace with a Dioxus interface hosted by Tauri:

| Component | Responsibility |
| --- | --- |
| `src/` | Dioxus application and camera-bubble interface |
| `src-tauri/` | Native window lifecycle, commands, and packaging |
| `kelios-capture` | Windows Graphics Capture or macOS CoreGraphics capture |
| `kelios-audio` | Microphone/system capture and local AI voice processing |
| `kelios-cam` | Camera capture, scaling, and background effects |
| `kelios-focus` | Zoom, cursor-following, and camera placement math |
| `kelios-hotkeys` | Global zoom hotkeys |
| `kelios-engine` | Recording pipeline orchestration |
| `kelios-encode` | FFmpeg encoding, audio muxing, and MP4 remuxing |

The main video path is:

```text
Windows capture -> focus/camera composition -> FFmpeg encoder -> MKV or MP4
```

Bounded frame channels favor realtime recording: when downstream processing
cannot keep up, stale frames are dropped instead of allowing memory use and
latency to grow without limit.

## Project Status

Kelios is under active development. The current application provides local
recording and presentation tools; it does not yet include a timeline editor,
transcription, cloud sharing, a teleprompter, or AI-assisted editing.
