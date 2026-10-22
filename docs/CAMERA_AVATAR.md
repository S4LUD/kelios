# Reactive camera avatar

## Where to find it

- Settings → Camera → Camera avatar.
- Recorder → camera arrow → Avatar.
- Floating recording controls → camera arrow → Avatar.

Windows x64 only at present. Uses the existing Advanced Camera entitlement.
Download the tracker explicitly once, then enable Avatar. A built-in original
avatar works without importing artwork. The webcam must be on and your face
visible for expressions to update. Downloading does not open the webcam or
enable Avatar. Downloads continue if this panel is closed.

## Artwork

Import a folder containing `idle.png`, `blink.png`, `talk.png`, and
`talk-blink.png`. All four must have identical dimensions, at most 2048 × 2048
and 8 MiB each. Kelios copies and validates them into its application data;
the original folder is not modified. Transparent pixels stay transparent;
there is no added backdrop, including for the built-in avatar. A background
already painted into a PNG stays visible. Use built-in avatar restores the default artwork.
A single photo is not automatically rigged or animated.

Alternatively, **Import VRM 1.0…** loads a rigged 3D character exported from
VRoid Studio. Head/neck movement, separate eye blinks and mouth opening animate
the character in the same transparent preview/recording pipeline. See
[VRM avatars](VRM_AVATARS.md) for supported materials, limits and diagnostics.

## Output and behavior

The same native composited frames feed the preview and the recorded camera
track. Screen video is unchanged. Existing recordings are unchanged. Camera
background, picture adjustments and mirror are bypassed in Avatar mode.
Image avatars also bypass content zoom; VRM avatars use it for 3D framing.
Bubble shape, size and placement still apply normally.

New separate camera tracks use VP9-alpha WebM (`camera.webm`) instead of H.264,
including when recording begins with the normal webcam so switching into Avatar
mid-recording does not lose alpha. The main screen recording and final export
keep their usual MP4/MKV behavior. Camera WebM is CPU-encoded with two threads
at the existing camera frame size; storage and CPU cost can exceed the former
H.264 camera track. Browser preview retains its alpha; export explicitly uses
libvpx's VP9 decoder, since FFmpeg's default VP9 decoder discards auxiliary alpha.
Previously recorded camera video cannot recover transparency flattened earlier.

OpenSeeFace reads a downscaled 320 × 180 BGR copy of Kelios's existing camera
feed, not a second webcam connection. Input is latest-frame-only, up to about
15 fps, using one inference thread. Camera capture and composition do not wait
for tracking. This is facial mouth-motion animation, not phoneme alignment or
microphone-driven lip sync. Image avatars average both eye states for a blink;
VRM avatars drive each eye separately. Threshold
hysteresis reduces flicker. Tracking older than 500 ms returns to the idle
avatar, never to raw camera pixels. A stopped worker is reported; disable and
re-enable Avatar to retry. The tracker stops with camera teardown, including
the existing five-second warm-standby delay when the camera is switched off.

The enabled preference survives restart. Restoration publishes safe idle before
asynchronous integrity verification; missing/corrupt resources leave safe idle
with an error instead of falling back to camera video.

## Distribution, privacy and resource budget

The optional official OpenSeeFace v1.20.5 Windows release ZIP is 126,395,285
bytes (~121 MiB), extracting to 219,034,573 bytes (~209 MiB). It is not bundled
into every Kelios installer. Installation requires 768 MiB free on the app-data
volume for download, staging and repair headroom. Verified download caches are
removed after installation; partial downloads remain resumable.

Source: https://github.com/emilianavt/OpenSeeFace/releases/tag/v1.20.5

Archive SHA-256:
`c9223f3547dce65b09705bb9ff74439b7d36e1c37bbe9668672711cf5aa31147`

Sorted file inventory SHA-256 (`relative/path:size:sha256\n`, all 219 files):
`52555561b6662a86e29e219d4cf61be9aca29f669f02146ad21047e03277b24b`

The upstream LICENSE, Licenses directory and sources remain in the downloaded
runtime. OpenSeeFace code/models use BSD-2-Clause; runtime dependencies retain
their own notices. This is a pinned legacy upstream binary, not a newly rebuilt
or independently security-certified Python/ONNX runtime. Runtime updates require
reviewing the archive, inventory, notices and acceptance checks again.

Webcam frames go only to the local child process through a pipe. Expression
packets bind to an ephemeral localhost UDP port. No frames or facial landmarks
are uploaded or persisted. HTTP is used only for the explicit tracker download.
The renderer holds at most one reusable output image plus the four imported
sprites (up to ~64 MiB decoded). Worker memory and throughput vary by hardware;
no universal CPU/RAM guarantee is claimed. No GPU is required or used by this
downloadable tracker.

## Verification and release checklist

Automated tests cover strict packet decoding, all four render states, alpha
compositing, aspect fit, expression hysteresis, stale tracking, malformed frames,
idle privacy fallback, safe archive paths and pinned runtime inventory. Explicit
acceptance tests extract the real upstream archive, reject tampering, and run
the real worker against synthetic frames before testing cancellation/reaping.
The existing Postman artifact simulation exercises the reused real HTTP
downloader's range/resume, retry, corruption, oversize and cancellation paths.
These tests do not establish human blink/mouth detection quality.

Before a public release, manually check Settings and both recorder entry points,
download cancellation/resume, offline restart, importing each supported artwork
size, face loss/reacquisition, camera switching and disconnecting, repeated
enable/disable, app exit, and a real recorded clip with blink/talk changes. Verify
camera-track playback and export match preview, screen pixels remain unchanged,
and no raw-face fallback occurs on tracker failure. Test representative Windows
10/11 hardware and accessibility/reduced-motion behavior. macOS runtime support
is deliberately unavailable, not production-qualified by this implementation.
