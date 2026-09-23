# Camera-Only Recording Plan

## Current limitation

Kelios currently requires a display, window, or selected area for every recording. The engine always starts screen capture and treats the camera as an optional overlay or separate secondary track.

The existing camera preview is also generated at 480×270. Reusing that preview feed directly for camera-only recording would produce unnecessarily low-quality output.

## Product behavior

Add an explicit recording source mode:

- **Screen** — retains the existing display, window, and area workflows.
- **Camera only** — records the selected camera as the primary visual source without creating a screen recording.

Camera-only mode should:

- Require an available, selected camera before recording starts.
- Support microphone and optional system audio.
- Support countdown, pause, resume, stop, and delete.
- Allow camera source switching while recording when the device transition succeeds.
- Use the existing recording toolbar and completion workflow.
- Hide display, window, and area selection controls while active.
- Produce a normal editable Kelios project.

## Architecture

### 1. Introduce a recording mode

Add a typed recording mode shared by the frontend and native shell:

```rust
enum RecordingMode {
    Screen,
    CameraOnly,
}
```

Pass this mode through the start-recording IPC contract and into the engine configuration. Do not represent camera-only mode by omitting or faking a capture target.

For `Screen`, preserve the existing capture-target validation. For `CameraOnly`, do not enumerate, resolve, or start a screen-capture source.

### 2. Create a dedicated camera-only engine path

The camera-only path should use the camera frame stream as its primary encoder input while reusing the existing infrastructure for:

- The shared media clock.
- Frame pacing and duplication.
- Microphone and system-audio capture.
- Pause and resume.
- Encoder finalization and cancellation.
- Recording statistics and completion reporting.

It must not create a black or transparent placeholder screen video.

### 3. Make the camera service resolution-independent

Open the physical camera once at a recording-quality resolution and publish a high-quality processed frame slot. Derive lower-resolution consumers from that shared feed:

- Recording encoder: selected/native recording resolution.
- Floating camera preview: downscaled UI resolution.
- Recorder-screen preview: downscaled UI resolution.

This avoids opening the camera twice and prevents the preview's current 480×270 resolution from limiting recorded quality.

Device negotiation should select the best supported mode for the requested output, with a practical initial ceiling of 1080p. The negotiated resolution and frame rate must be reported rather than assumed.

### 4. Define standalone output orientation

Camera-only output should support:

- **Landscape** — 16:9.
- **Portrait** — 9:16.

The selected rectangle or portrait camera shape can initialize the output orientation. Circle remains a visual mask inside a rectangular video canvas because MP4 does not reliably support alpha transparency.

Cropping must use aspect-fill with a centered crop by default. It must never stretch the camera image.

### 5. Represent camera-only projects correctly

A camera-only project should contain the camera recording as its primary visual track, not as an overlay positioned over a nonexistent screen track.

The project/editor pipeline must distinguish between:

- An uncomposited camera track used as the base visual.
- A camera track with composition metadata used as a screen-recording overlay.

The editor preview already falls back to another visual track when no screen track exists, but the export graph must be updated to use an uncomposited camera track as the base video. Camera tracks with composition rectangles must continue to render as overlays.

Timeline controls, icons, clip edits, undo/redo, and export quality selection must work for camera-only projects.

### 6. Recorder UI

Add **Camera only** as a clear source option rather than overloading the camera enable button.

When selected:

- Show the camera source and output orientation controls.
- Hide display, window, and area source controls.
- Disable recording with an actionable message when no camera is available.
- Keep microphone, system-audio, camera effects, background, and quality settings available.
- Persist the selected recording mode only if product behavior explicitly calls for it; otherwise default new sessions to Screen.

## Failure handling

- If the camera cannot start, recording must not begin.
- If the camera disconnects before the first frame, return a clear error and clean up all started audio resources.
- If the camera disconnects during recording, stop safely and surface a recoverable failure instead of silently producing a frozen recording.
- A failed live camera switch must retain the current device and recording.
- Partial output must follow the existing recovery policy.

## Validation

Add automated coverage for:

- Camera-only start without a screen target.
- Rejection when no camera is available.
- Landscape and portrait aspect-fill without stretching.
- Frame pacing when the camera delivers fewer frames than the output rate.
- Pause/resume timeline continuity.
- Camera switching during recording.
- Microphone-only, system-audio-only, mixed-audio, and video-only output.
- Device loss and encoder failure cleanup.
- Camera-only project validation and round-trip decoding.
- Editor preview with no screen track.
- Export with an uncomposited camera track as the base visual.
- Existing screen-plus-camera overlay behavior remaining unchanged.

## Definition of done

- Camera-only recording never starts screen capture.
- Recorded video uses a high-quality camera feed rather than the 480×270 preview feed.
- Landscape and portrait output preserve camera proportions without distortion.
- Audio remains synchronized through pause and resume.
- Camera-only projects open, edit, save, recover, and export correctly.
- Existing display, window, and area recording behavior is unchanged.
- Workspace formatting, checks, strict linting, and tests pass.
