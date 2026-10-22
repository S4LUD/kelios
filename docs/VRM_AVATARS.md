# VRM 1.0 avatars

Kelios imports self-contained VRM 1.0 characters exported by VRoid Studio.
OpenSeeFace supplies local webcam tracking; a native wgpu renderer produces
transparent camera frames shared by the floating preview, recording compositor,
and separate alpha-capable camera track. Blender/VRoid Studio need not run.

## Supported first-version profile

- VRMC_vrm specVersion `1.0`, embedded glTF binary geometry and PNG/JPEG textures.
- Humanoid skinning, head/neck rotation, left/right blinking and `aa` mouth morphs.
- Mirrored left/right self-view and corrected downward/upward nod direction.
- Eight distinct, stable tracking packets over at least 350 ms calibrate the
  head's neutral pose; startup noise is not applied to the model. **Recenter**
  resets that calibration while you face forward. Tracking older
  than 500 ms eases back to neutral with eyes open and mouth closed.
- Smoothed motion, lowered idle arms and fixed lighting.
- Avatar zoom (1–3×), vertical position (-100–100), and Upper body / Face &
  shoulders / Face presets. Zoom retains headroom instead of centering on the
  torso. These change the native 3D view, not the bubble's desktop bounds.
- Base-color textures, opaque/masked/blended materials and double-sided meshes.
- 512 × 512 native GPU target, rendering capped at approximately 30 fps.
- Existing built-in and four-image avatars remain available.

This is not a complete VRM extension implementation. Spring-bone hair/clothing
physics, constraints, gaze tracking, material/UV expression bindings, advanced
MToon shading/outlines/matcaps and full-body tracking are not implemented. Do not
advertise those features. Only position morphs drive blink/mouth expressions.

## Import and safety

Choose **Camera → Avatar → Import VRM 1.0…**. Review the model name/author and
confirm you have permission to use it. Import does not grant copyright rights
or permit redistribution. Imported models are private local assets, not bundled
application resources and are never uploaded by this feature.

Limits: 64 MB file, 512 nodes, 128 meshes, 256 primitives, 300,000 rendered
vertices, 900,000 indices, 256 joints per skin, 64 embedded textures, 4096 × 4096
per texture and 256 MB total decoded texture pixels. External resources, malformed
references, cyclic/multiply-parented hierarchies and unsupported required
extensions are rejected. Head, blink (or left/right blink) and aa expressions are
required. Import validation and GPU warm-up happen off the UI thread.

Art is staged under the same app-data parent and published by directory rename.
Failure before publication leaves the previous art/configuration untouched;
rename failure attempts to restore the previous directory. An inactive avatar
stays inactive after import; enabling uses the imported character. Switching to
images or the built-in avatar replaces the active model and its installed art.
Restarting restores the selected art when avatar mode is enabled.

Tracking failures do not expose the raw webcam. GPU failures retain the last
safe rendered frame (or a transparent frame before the first successful render)
and surface an error. CPU OpenSeeFace tracking still requires the optional
Windows x64 tracker. Adding a GPU renderer does not add macOS tracker support.

## Native command contract

Existing `get_camera_avatar_state` adds `vrm: bool` and
`model_name: string | null`; existing properties remain unchanged. Model name is
display text only, never HTML. UI polling does not reload or render the model.

`choose_camera_avatar_vrm` takes no path/payload. Only `main` and
`camera-controls-menu` callers are allowed; native AdvancedCamera authorization
is checked before opening a file picker. Returns the existing `OpResult<bool>`
envelope: `ok: true` for completion/cancellation, `ok: false` and a useful error
for invalid/unsupported files, denied access or renderer initialization failure.
The operation opens only the user-selected local file. It adds no HTTP endpoint,
provider API, authentication flow or network dependency.

`recenter_camera_avatar` takes no payload and uses the same trusted-caller and
AdvancedCamera checks. It resets the renderer's neutral calibration without
changing zoom, vertical position, art, camera capture or tracker input. The
avatar holds neutral until stable fresh packets establish its new reference.
`get_camera_avatar_state.calibrated` reports readiness; the panel displays
“Face forward to center…” while collecting. Poor 3D fits (nonfinite or above
100 error) do not drive head rotation.

## Verification

Run `cargo test -p kelios-cam --locked --lib` for parser/tracker/sprite regression
tests. To inspect a real avatar without opening the camera or changing app art:

```
cargo run -p kelios-cam --locked --example vrm-check -- path/to/avatar.vrm target/vrm-check
```

The diagnostic writes idle, blink, talk and turn PNGs, checks transparency and
distinct expression pixels, and exercises native GPU skinning/render/readback.
The source model is read-only. These synthetic tracking tests do not replace
live webcam, preview/recording timing, GPU-loss and low-end device QA.

## Framing command

`set_camera_avatar_framing` takes `{ "zoom": 160, "vertical": 0 }` and returns
the existing `OpResult` envelope with the accepted pair. Zoom must be an integer
100–300, vertical an integer -100–100. Only trusted main/camera-settings windows
with AdvancedCamera access can write. Preferences are persisted before the live
renderer is updated; errors leave the previous framing unchanged. Writes are
serialized/debounced by the controls and later drafts survive older responses.
Avatar zoom is separate from webcam zoom: the avatar command changes only
`camera_avatar_zoom_percent` and the renderer's avatar configuration. The camera
zoom command/buttons continue to change only webcam image zoom. The camera
shape still clips the outside edge; choose a preset and adjust vertical position
to keep the intended face/shoulder area inside that shape.

Avatar zoom and vertical position survive restart and stale whole-preference saves.
They affect newly generated camera frames, including recordings, without
reloading the model or restarting the tracker. They do not reframe old footage.
Tracking always reads the unzoomed raw capture slot, never composited or zoomed
avatar/camera pixels. The default avatar zoom is 100%; no old shared webcam zoom
value is copied into this new independent preference.
