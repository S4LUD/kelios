# Kelios

Kelios is a desktop screen recorder and non-destructive video editor.
Record a display or application window, or create a project from imported video,
images and audio. Projects and recordings stay on your computer.

Application features are free without a license, subscription or account.
Large caption and voice-generation packs install on demand and then work offline.
The optional AI assistant uses your own provider credentials; provider usage may
cost money. See [AI privacy](docs/AI_PRIVACY.md) for outgoing data and key storage.

## Features and platform

- Screen/window recording with microphone, system audio, camera and Smart Zoom.
- Timeline trim, split, speed, links, intentional gaps and Undo/Redo.
- Canvas layouts, filters, transitions, text, captions and region blur.
- Imported/generated audio trimming and standalone WAV export.
- Offline Kokoro narration and optional multilingual VoxCPM2 generation/cloning.
- Optional reactive image and VRM 1.0 camera avatars on Windows.
- Optional AI-assisted editing with native validation and reviewable changes.
  Timeline/effect/caption tools share the manual editor. Cleanup and saved style
  presets run directly through the assistant using Ask for approval / Full access.
  Generation, imports and exports retain their existing controls.
  Project chat history stays on this device; Export chat / Import chat transfers
  conversations manually between computers.
  Bundled editing skills guide multi-step tasks. A local timeline inspection is
  reused between messages and refreshed after manual edits, AI edits or Undo/Redo.
  Type `@` in chat to search and attach exact timeline clips or captions.
  See the [executable capability inventory](docs/AI_TOOL_CAPABILITIES.md).

Windows is the currently released platform. macOS source and signed-build tooling
exist, but installed releases and Windows feature parity still require
[qualification](docs/MACOS_PARITY_AUDIT.md). Linux is not supported.
Resource needs vary by feature: VoxCPM2 and cloning are substantially heavier
than recording or Kokoro. GPU acceleration requires its separate compatible
runtime; see [voice generation](docs/VOXCPM2.md).

## Recordings and projects

**Combined media** records screen and mixed audio into one video.
**Separate media** (default) stores synchronized source tracks and `project.json`
in a project folder. Muted periods remain synchronized silence.

Recordings and new projects use `Kelios Recordings` inside Videos, falling back
to Documents and then the working directory if necessary. MP4 capture first
writes MKV and remuxes after Stop; failed remuxing preserves the MKV.

Use **Projects → New project** to edit without recording. See the
[editor guide](docs/EDITOR.md) for media, links, captions, effects and export.
Camera and avatar controls are covered in [camera setup](docs/CAMERA_AVATAR.md).

## Development

Install a recent stable Rust toolchain, Tauri CLI 2, Dioxus CLI 0.7, and FFmpeg.
Windows also needs Microsoft C++ Build Tools and WebView2 Runtime. macOS port
work needs Xcode Command Line Tools and macOS 13 or newer.

```powershell
rustup target add wasm32-unknown-unknown
cargo tauri dev
```

Tauri starts the Dioxus development server automatically. FFmpeg must be on
`PATH`, or set `KELIOS_FFMPEG` to its executable. Production builds package it
as a sidecar.

The Tauri hooks also build the small live-transcription helper; speech models
stay in the optional captions pack. Before direct native Cargo checks, prepare
the helper with `node scripts/prepare-transcript-worker.mjs --dev`.

```powershell
cargo test --workspace --all-targets
cargo check --workspace --all-targets
node scripts/test-release-offline.mjs
```

Optional real-model, browser, GPU and installed-app tests require their documented
runtimes/hardware. Compilation or mocked tests alone do not establish release
quality. Generated diagnostics and acceptance output belong under ignored `target/`.

## Builds and distribution

```powershell
cargo tauri build
pwsh -File scripts/build-windows.ps1
```

The Windows wrapper builds EXE/MSI installers and stages release-friendly copies
under `target/release/installers/`. Names follow `src-tauri/tauri.conf.json`:
`Kelios-Setup-<version>-x64.exe` and `Kelios-<version>-x64.msi`.
Original Tauri outputs remain under `target/release/bundle/`.

To stage existing outputs without rebuilding, use
`pwsh -File scripts/package-windows-installers.ps1`; `-Plan` previews names and
`-Bundles nsis` selects EXE only. Existing different artifacts are not overwritten.

The Rust GitHub workflow checks pushes/PRs to main. Installer workflows are
manually triggered and do not automatically create GitHub Releases. Windows
artifact upload is off by default and remains subject to FFmpeg source-closure
checks. See the [distribution review](docs/FFMPEG_DISTRIBUTION_REVIEW.md).

The macOS workflow targets Apple Silicon and Intel, builds pinned FFmpeg source,
and requires signing/notarization credentials in the protected `production`
environment: `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_ID`,
`APPLE_PASSWORD`, and `APPLE_TEAM_ID`. Workflow configuration does not certify
an installed Mac release.

Voice/caption packs are separate from the base installer. Existing packs are
reused and persist in app data across updates; see
[offline pack maintenance](docs/OFFLINE_PACKS.md). Preserve all third-party
licenses, model notices and corresponding-source material when distributing.

## Architecture and source organization

The Dioxus interface lives in `src/`; native Tauri commands, windows and packaging
live in `src-tauri/`. Workspace crates separate capture, audio, camera, focus,
hotkeys, engine, encoding, project schema/edits and AI contracts.
Recording follows capture → composition → encoder; bounded queues prefer current
frames over growing latency. Editing changes project metadata and derived output
without rewriting original media.

Keep production modules below 500 production-code lines, splitting by real
responsibilities rather than arbitrary fragments. This applies to application,
library, native-service, production-script and UI stylesheet code. Dedicated
tests, inline test modules and test-only helpers are excluded; do not split or
move tests merely to satisfy the limit. Generated output, dependencies, managed
skills, documentation, lockfiles and configuration/data files are also excluded.
Do not compress formatting to disguise complexity. Existing build and test
checks do not automatically enforce this limit.

## Feedback

Settings → Feedback sends a user-written message without automatically attaching
recordings, screenshots, logs or credentials. The signed relay stores delivery
metadata/hashes rather than message text; Discord receives the submitted message.
See the [feedback API contract](docs/feedback.openapi.yaml).

## Documentation

| Area | Maintained references |
| --- | --- |
| Editing | [Editor](docs/EDITOR.md), [Camera/avatars](docs/CAMERA_AVATAR.md), [VoxCPM2](docs/VOXCPM2.md) |
| Offline engines | [Installation](docs/OFFLINE_PACKS.md), [Caption provenance](docs/local-speech.md), [Kokoro provenance](docs/local-voice.md) |
| AI assistant | [Usage/recovery](docs/AI_RELEASE_HELP.md), [Tool registry](docs/AI_TOOL_CAPABILITIES.md), [Privacy](docs/AI_PRIVACY.md), [Native analysis contract](docs/AI_ANALYSIS_API_CONTRACT.md) |
| Maintenance | [Release checklist](docs/release-checklist.md), [Native previews](docs/NATIVE_GPU_SOURCE_PREVIEWS.md), [macOS qualification](docs/MACOS_PARITY_AUDIT.md), [FFmpeg review](docs/FFMPEG_DISTRIBUTION_REVIEW.md) |
