# Kelios

Kelios is a local-first desktop screen recorder and non-destructive editor for
creating polished screen demos, walkthroughs, and presentations. It records a
display or application window together with microphone audio, system audio, a
movable camera bubble, and cursor-focused zoom effects.

Recordings stay on the computer. Kelios does not require an account or upload
media to a hosted service.

## Current Features

### Recording

- Single application instance per app identity; launching again restores the
  existing window from minimized/tray state without resetting the workspace
- Visual capture-target picker for displays and application windows
- Native Windows and macOS capture with cursor rendering and click feedback
- Automatic display refresh rate, 24, 30, and 60 FPS modes
- MP4 and MKV output with hardware H.264 detection and FFmpeg fallback
- Full-screen animated countdown with a skip action
- Synchronized pause and resume
- Draggable floating recording controls with stop, pause/resume, and live
  microphone mute/unmute
- Taskbar-aware recording-toolbar and popup placement within the monitor's
  usable area, including after dragging, resizing and DPI changes
- Capture-excluded screen drawing palette with pen, highlighter, shapes,
  colors, erasing, undo, redo, and clear controls
- Microphone activity feedback directly on the floating mic icon
- Optional draggable live output monitor, which can be disabled to avoid its
  preview rendering and frame-transfer work
- Automatic application minimization while recording and restoration after
  stopping
- In-app completion actions and native system notifications

### Audio

- Selectable microphone and system-audio sources on Windows and macOS
- Independent microphone and system-audio input levels
- Live input meters that return to zero during silence
- Offline DeepFilterNet3 microphone noise reduction on Windows (model embedded)
- Choice of RNNoise or DeepFilterNet3, with optional Studio voice enhancement
- Temporary microphone test recording and playback in Audio settings
- Runtime microphone muting that writes synchronized silence without stopping
  capture or shifting the timeline

Audio settings offer RNNoise and the pinned DeepFilterNet3 model, both embedded
and entirely offline. Recording captures raw microphone audio; cleanup runs on
a background worker after Stop, before the completed project becomes editable.
Standard applies the chosen noise suppressor alone; Studio adds voice leveling,
EQ and compression. Off keeps raw audio. The original microphone is retained,
and system audio is never fed through a speech model. Cleanup writes a separate
WAV, preserves sample duration and compensates model lookahead. Failed cleanup
keeps the original project/audio and shows a warning rather than silently
switching models. For combined recordings, the original MP4/MKV remains raw;
editor preview/export use the derived audio.

Audio settings can record a temporary, maximum 30-second microphone sample,
process it with the selected settings, and play it back. No project or disk file
is created, and leaving Audio settings discards the sample. The test limit does
not apply to normal recordings. Real voice/animal-noise quality and installed
Windows A/V testing remain required; noise reduction does not guarantee removal
of every chicken call. Verify bundled model/notices with
`node scripts/verify-deepfilternet-distribution.mjs`.

### Camera and composition

- Draggable camera preview with circular and rectangular layouts
- Three preview sizes with compact, capture-hidden controls
- Camera background blur, solid color, and custom background images without a
  green screen
- Camera reuse across source changes to avoid unnecessary device restarts
- Camera-only separate recording track when separate media is enabled
- Camera shape preserved as non-destructive project metadata and reproduced in
  the editor

### Editor foundation

- Recorder and editor workspaces inside the same native application window
- Project library with thumbnails, editable project names, and permanent
  recording deletion
- Versioned project manifest with synchronized screen, camera, microphone,
  system audio, annotations, captions, sound effects, stickers, and
  generated-voice track types
- Synchronized vector annotation tracks for separate-media projects, with
  combined recordings baking annotations directly into the video
- Combined recordings reopen as a screen lane with their embedded mixed-audio
  lane
- Separate-media recordings preserve clean synchronized source tracks
- Video preview with custom playback, rewind, and forward controls
- Audio playback synchronized with the edited visual sequence
- Audio waveforms and cached project metadata
- Selectable clips with non-destructive trim, split, crop, position, scale,
  opacity, mute, volume, reorder, delete, and close-gap operations
- Bounded per-project undo and redo history
- Draggable playhead, frame-snapped seeking, horizontal scrolling, timeline
  zoom, and adaptive millisecond labels

Kelios currently captures an entire browser window, not an individual browser
tab.

## Recording Formats

Kelios supports two recording workflows:

- **Combined media:** saves one video containing the screen and mixed audio.
- **Separate media:** saves a Kelios project folder containing synchronized
  screen, camera, microphone, and system-audio assets plus `project.json`.

Separate media is enabled by default and recommended when the recording will be
edited. Muted microphone periods remain present as silence, so all tracks keep
the same project clock.

Completed recordings are saved to `Kelios Recordings` inside the user's Videos
folder. If that folder is unavailable, Kelios falls back to Documents and then
the current working directory.

MP4 recording uses an intermediate MKV file and remuxes it after recording is
stopped. If MP4 remuxing fails, Kelios preserves the MKV recording instead of
discarding it.

## Platform Support

- **Windows:** display and application-window recording, microphone and system
  audio, camera capture and effects, cursor/click tracking, global zoom
  shortcuts, capture-excluded controls, and hardware-assisted output.
- **macOS 13+:** display and application-window recording, microphone and
  system audio, camera capture and effects, cursor/click tracking, global zoom
  shortcuts, and hardware-assisted output.
- **Linux:** not currently supported.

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

Production builds package FFmpeg as an external binary. FFmpeg is required
when packaging the application.

## Development

Run the desktop application in development mode:

```powershell
cargo tauri dev
```

The Tauri configuration starts the Dioxus development server automatically.

Run the complete Rust test suite:

```powershell
cargo test --workspace --all-targets
```

Run a compile check without launching the application:

```powershell
cargo check --workspace --all-targets
```

## Source organization

Keep production modules below 500 production-code lines, splitting by real
responsibilities rather than arbitrary fragments. This applies to application,
library, native-service, production-script and UI stylesheet code. Dedicated
tests, inline test modules and test-only helpers are excluded; do not split or
move tests merely to satisfy the limit. Generated output, dependencies, managed
skills, documentation, lockfiles and configuration/data files are also excluded.
Do not compress formatting to disguise complexity. Existing build and test
checks do not automatically enforce this limit.

## Production Build

Create the optimized application and platform installer with:

```powershell
cargo tauri build
```

For Windows x64, use this wrapper to build both installer formats and stage
release-friendly filenames automatically:

```powershell
pwsh -File scripts/build-windows.ps1
```

With the current `0.1.1` app version, the release copies are:

```text
target/release/installers/Kelios-Setup-0.1.1-x64.exe
target/release/installers/Kelios-0.1.1-x64.msi
```

Names follow the version in `src-tauri/tauri.conf.json`; no app identity or MSI
upgrade settings are changed. The original Tauri outputs remain intact. To
stage an already built installer without rebuilding, run
`pwsh -File scripts/package-windows-installers.ps1`; add `-Bundles nsis` for EXE
only. `-Plan` previews names without writing files. Staging verifies embedded
versions and hashes, and refuses to overwrite different existing release files.
Use PowerShell 7 (`pwsh`). For a custom Cargo output layout, pass its bundle
folder to the packaging command using `-BundleDirectory`.

Release builds use link-time optimization and can take several minutes. Build
artifacts are written beneath `target/release/` and platform installers beneath
`target/release/bundle/`.

### GitHub Actions builds (no GitHub Releases)

The `Rust` workflow runs checks on pushes and pull requests to `main`.
For a Windows installer build, choose **Actions → Build Windows installer
(no release) → Run workflow**. It prepares verified offline resources, runs
tests, and builds an optimized NSIS installer. The job records the checksum.
Uploads are off by default: the current Windows FFmpeg source-closure gate
still blocks distributing installer binaries, including Actions artifacts.
Enabling `upload_artifact` must pass that gate before any installer is uploaded.
These workflows create no tags or GitHub Releases and do not run on tag pushes.

### Signed macOS build artifacts

The `Build macOS installers (no release)` workflow manually builds separate
Apple Silicon and Intel DMGs. It builds FFmpeg from pinned
official source, rejects package-manager-linked sidecars, signs with the
hardened runtime, submits to Apple for notarization, validates the staple and
Gatekeeper assessment, and uploads installers plus matching source archives as
workflow artifacts only. There is no automatic release-publishing job.

Configure the protected `production` GitHub environment with these secrets:

- `APPLE_CERTIFICATE`: base64-encoded Developer ID Application `.p12`
- `APPLE_CERTIFICATE_PASSWORD`: password used when exporting the `.p12`
- `APPLE_ID`: Apple Developer account email
- `APPLE_PASSWORD`: app-specific password for that Apple ID
- `APPLE_TEAM_ID`: Apple Developer Team ID

The signed macOS build intentionally fails instead of emitting an unsigned or
unnotarized customer artifact when
any credential or verification is missing.

## Architecture

Kelios is a Rust workspace with a Dioxus interface hosted by Tauri:

| Component | Responsibility |
| --- | --- |
| `src/` | Dioxus recorder, editor, and floating-window interfaces |
| `src-tauri/` | Native commands, window lifecycle, notifications, and packaging |
| `kelios-capture` | Native display and application-window capture |
| `kelios-audio` | Microphone/system capture, mixing, stems, and local voice processing |
| `kelios-cam` | Camera capture, scaling, and background effects |
| `kelios-focus` | Zoom, cursor-following, and camera placement math |
| `kelios-hotkeys` | Global zoom hotkeys |
| `kelios-engine` | Recording pipeline, synchronization, and runtime controls |
| `kelios-encode` | FFmpeg encoding, audio muxing, and crash-safe MP4 remuxing |
| `kelios-project` | Versioned timeline schema, validation, edits, and waveforms |

The main recording path is:

```text
native capture -> focus/camera composition -> FFmpeg encoder -> MKV or MP4
```

Bounded frame and audio queues favor real-time recording. When downstream
processing cannot keep up, stale frames are dropped instead of allowing memory
use and latency to grow without limit. Audio writers use the shared media clock
and emit silence for missing or muted input so tracks remain synchronized.

The editor is non-destructive: operations update project metadata while source
media remains unchanged.

## Project Status

Kelios is under active development. Recording, non-destructive editing/export,
subtitle import, captions, teleprompter tools and the AI assistant are
implemented. Real-provider and hardware/release acceptance is not complete;
automatic transcription/subjective cleanup and cloud sharing are not advertised
as available features.

The assistant uses one versioned editing policy for OpenAI-compatible and Claude
providers. It emphasizes purposeful pacing, readable captions, restrained effects
and plain-language responses while keeping suggestions within registered tools,
approved evidence and the user's approval setting. The policy lives in
`src-tauri/src/app/ai/editing_instructions.rs`; it does not grant media access or
replace native edit validation. Offline tests cover prompt delivery and permission
boundaries, not live-model editing quality.

## Feedback

Settings → Feedback lets users send a message, bug report, or idea to the Kelios
team. It works without a license and never automatically attaches recordings,
screenshots, logs, or credentials. Messages are relayed through a Supabase Edge
Function; the Discord webhook is stored only in Supabase Vault, not in the app.

The relay verifies installation signatures, rate-limits submissions, disables
Discord mention pings/link previews, and deduplicates confirmed requests.
Uncertain delivery is not automatically retried. Postgres stores delivery
metadata and hashes rather than message text; Discord receives the submitted
message. See [the feedback API contract](docs/feedback.openapi.yaml).

Qualification: 16 backend test groups passed; 143 native tests passed (three
explicit/manual cases skipped). WASM and native release compilation passed.
One labelled live Discord integration message was confirmed; replay returned
success with the same delivery record, without posting again. Installed-app UI
acceptance remains a user test. No app/dev session was launched for these checks.

## Project documentation

- [Release checklist](docs/release-checklist.md)
- [Assistant usage and recovery](docs/AI_RELEASE_HELP.md)
- [Registered tools and exclusions](docs/AI_TOOL_CAPABILITIES.md)
- [AI privacy and retention](docs/AI_PRIVACY.md)
- [Native preview architecture](docs/NATIVE_GPU_SOURCE_PREVIEWS.md)
- [Native analysis-service contract](docs/AI_ANALYSIS_API_CONTRACT.md) — not exposed in chat
- [FFmpeg distribution review](docs/FFMPEG_DISTRIBUTION_REVIEW.md) — deferred, not approved

## Optional offline speech packs

Voice engines and automatic-caption models use a one-time **Download and
install** flow and then work offline. Heavy model packs are not included in
the base installer. Existing packs are reused where available; downloaded
packs persist in application data across updates. See
[offline pack installation and verification](docs/OFFLINE_PACKS.md).
