# Kelios

Kelios is a local-first desktop screen recorder for creating polished screen
demos and presentations. It records a display or an individual application
window together with microphone audio, system audio, a movable camera bubble,
and cursor-focused zoom effects.

Recordings stay on the computer. Kelios does not require an account or upload
recordings to a hosted service.

## Current Features

- Visual capture-target picker for displays and application windows
- Native display, region, and application-window capture on Windows and macOS
- Cursor rendering and click feedback on both desktop platforms
- Selectable microphones and system-audio capture on Windows and macOS
- Local AI microphone noise suppression, automatic leveling, and optional studio voice enhancement
- Optional separate-media projects with synchronized screen, camera, microphone, and system-audio tracks
- Draggable camera preview with circular and rectangular layouts
- Camera resizing and capture-hidden preview controls
- Capture-excluded live recording monitor: fullscreen on a secondary display or compact and draggable on a single display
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

- Windows and macOS 13+ support display, region, and application-window
  recording; microphone and system audio; camera capture and effects;
  cursor/click tracking; global zoom shortcuts; and hardware-assisted output.
- Linux is not currently supported.

On first use, macOS asks for Screen Recording, Camera, and Microphone
permissions as the corresponding features are enabled. Usage descriptions and
hardened-runtime entitlements are included in signed production bundles.

## Requirements

For local development, install:

- A recent stable Rust toolchain with the `wasm32-unknown-unknown` target
- On Windows: Microsoft C++ Build Tools and WebView2 Runtime
- On macOS: Xcode Command Line Tools and macOS 13 or newer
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

### Production macOS release

The `Release macOS` GitHub Actions workflow builds separate Apple Silicon and
Intel DMGs from a `v*` tag or a manual dispatch. It builds FFmpeg from pinned
official source, rejects package-manager-linked sidecars, signs with the
hardened runtime, submits to Apple for notarization, validates the staple and
Gatekeeper assessment, and publishes both architectures for tagged releases.

Configure the protected `production` GitHub environment with these secrets:

- `APPLE_CERTIFICATE`: base64-encoded Developer ID Application `.p12`
- `APPLE_CERTIFICATE_PASSWORD`: password used when exporting the `.p12`
- `APPLE_ID`: Apple Developer account email
- `APPLE_PASSWORD`: app-specific password for that Apple ID
- `APPLE_TEAM_ID`: Apple Developer Team ID

The tag must exactly match the configured application version. For example,
version `0.1.0` must be released with tag `v0.1.0`. A release intentionally
fails instead of emitting an unsigned or unnotarized customer artifact when
any credential or verification is missing.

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
| `kelios-capture` | Native display, region, and application-window capture |
| `kelios-audio` | Microphone/system capture and local AI voice processing |
| `kelios-cam` | Camera capture, scaling, and background effects |
| `kelios-focus` | Zoom, cursor-following, and camera placement math |
| `kelios-hotkeys` | Global zoom hotkeys |
| `kelios-engine` | Recording pipeline orchestration |
| `kelios-encode` | FFmpeg encoding, audio muxing, and MP4 remuxing |

The main video path is:

```text
native capture -> focus/camera composition -> FFmpeg encoder -> MKV or MP4
```

Bounded frame channels favor realtime recording: when downstream processing
cannot keep up, stale frames are dropped instead of allowing memory use and
latency to grow without limit.

## Project Status

Kelios is under active development. The current application provides local
recording and presentation tools; it does not yet include a timeline editor,
transcription, cloud sharing, a teleprompter, or AI-assisted editing.
