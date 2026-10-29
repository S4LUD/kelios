# Camera appearance and avatars

Open the recorder's camera arrow, **Settings → Camera**, or the floating
recording toolbar's camera arrow. Appearance controls affect the live preview
and newly recorded camera frames; they do not rewrite existing recordings.
Opening settings does not enable the camera.

## Camera appearance

Background choices are Off, Blur, Color and Custom image. Filters and Enhance
adjust the camera look. Reset camera look restores neutral picture settings
without changing the source, background, mirror or bubble placement.

Camera content zoom (1–3×) is separate from bubble size and screen-recording
zoom. Avatar zoom is a third, independent control and never changes tracker
input. Recording starts preserve a camera bubble's manually chosen position.

## Image avatars

Avatar mode is currently Windows x64 only. Enable the webcam and explicitly
install the optional tracker, then enable **Use avatar**. Tracking requires a
visible face. The built-in avatar works without importing artwork.

Custom artwork is a folder containing `idle.png`, `blink.png`, `talk.png`, and
`talk-blink.png`: identical dimensions, at most 2048×2048 and 8 MiB per image.
Import copies and validates the files; originals stay unchanged. Transparency
is preserved in preview and saved recordings. A painted background remains
visible, and a single photograph is not automatically rigged.

The tracker receives a latest-frame-only, downscaled 320×180 copy of the existing
camera feed, up to about 15 fps with one inference thread. It does not open a
second camera. Animation follows facial mouth motion rather than audio phonemes
or microphone activity. Stale tracking returns to safe idle, never raw webcam
pixels. Background/picture effects are bypassed in avatar mode.

New separate camera tracks use VP9-alpha WebM. Preview preserves alpha; export
uses libvpx's VP9 decoder because FFmpeg's default decoder can discard it.
The main screen recording/final video retain their usual output formats.
Previously flattened recordings cannot recover transparency. Alpha encoding can
cost more CPU/storage than the previous H.264 camera track.

## VRM 1.0 characters

Import a self-contained VRM 1.0 exported from VRoid Studio. Blender and VRoid
Studio do not need to remain open. The native wgpu renderer supports humanoid
skinning, head/neck motion, independent blinks and `aa` mouth morphs, with
base-color textures, double-sided meshes and opaque/masked/blended materials.
The render target is 512×512, capped at approximately 30 fps.

Spring-bone physics, full-body/gaze tracking, constraints, material/UV expression
bindings and advanced MToon shading/outlines/matcaps are not implemented.
Only position morphs drive blinking and mouth animation.

Use Upper body, Face & shoulders, or Face presets, then adjust **Avatar zoom**
(1–3×) and vertical position (-100–100). The bubble's shape still clips its outer
edge. **Recenter** calibrates a neutral pose while facing forward; fresh stable
packets are required before applying head motion. Lost tracking eases to neutral.
GPU failure keeps a safe rendered/transparent frame and reports an error.

Import limits: 64 MB file, 512 nodes, 128 meshes, 256 primitives, 300,000 rendered
vertices, 900,000 indices, 256 joints per skin, 64 embedded textures, 4096×4096 per
texture and 256 MB decoded texture pixels. Required head/blink/aa expressions,
hierarchies and references are validated. External resources and unsupported
required extensions are rejected. Import/GPU warm-up run off the UI thread.

Models remain private local assets. Import does not grant redistribution rights.
The native picker supplies the path; display metadata is text, never HTML.
`choose_camera_avatar_vrm`, `recenter_camera_avatar` and
`set_camera_avatar_framing` accept only trusted camera/main-window callers.
Framing preferences are saved independently of webcam zoom. Failed import leaves
the previous character/configuration intact.

## Tracker provenance and privacy

The optional [OpenSeeFace v1.20.5 Windows runtime](https://github.com/emilianavt/OpenSeeFace/releases/tag/v1.20.5)
is 126,395,285 bytes compressed and 219,034,573 bytes extracted. Installation
requires 768 MiB free for download/staging/repair. Partial downloads resume;
verified caches are removed after activation.

- Archive SHA-256: `c9223f3547dce65b09705bb9ff74439b7d36e1c37bbe9668672711cf5aa31147`.
- Sorted 219-file inventory SHA-256: `52555561b6662a86e29e219d4cf61be9aca29f669f02146ad21047e03277b24b`.

OpenSeeFace code/models use BSD-2-Clause; dependency notices, upstream licenses
and source remain in the pack. This is a pinned upstream binary, not an
independently security-certified runtime. Updates require new inventory,
notice review and runtime qualification.

Frames pass to a local child through a pipe; expression packets use ephemeral
localhost UDP. This feature does not upload or persist frames/landmarks. HTTP is
used only for explicit tracker download. Tracking uses CPU; VRM rendering uses
GPU. Performance varies by device; macOS tracker support is not implemented.

## Maintainer checks

```powershell
cargo test -p kelios-cam --locked --lib
cargo run -p kelios-cam --locked --example vrm-check -- <avatar.vrm> <output-folder>
```

The VRM diagnostic reads the model without opening a camera or changing app art,
and writes synthetic-pose images. Automated packet/import/render tests do not
replace live blink/mouth, GPU loss, camera disconnect, transparency and actual
preview/recording/export checks. Use the [release checklist](release-checklist.md).
