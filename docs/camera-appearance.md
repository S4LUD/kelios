# Live camera appearance

Open the **camera chevron on the recorder** for background,
mirror, filters and enhancement. The recording toolbar's camera chevron opens
the same appearance controls during capture. The camera preview toolbar only
contains preview size and shape controls; it has no appearance button.
Background and mirror controls
work before recording as well as during it. The Background, Filters and Enhance
tabs share a monitor-bounded popup; the small portrait bubble keeps its controls
compact. In release builds the popup is capture-excluded, like the existing
recording controls. Development defaults are described below.

For image zoom in the camera bubble, open **…**, then the image-zoom mode button.
The minus/plus buttons now change camera content from 1× to 3× in 0.1× steps;
the value button resets to 1×. Switch back for bubble resize and shape controls.
Camera zoom is also available in the recorder appearance panel. Neither mode
changes the bubble's dimensions or screen-capture zoom. Changes affect preview
and subsequent camera recording frames; existing recordings remain unchanged.

The popup has an opaque, dedicated surface rather than shared dropdown styles:
352 logical pixels wide, capped at 560 logical pixels or the monitor's available
height. Background choices use two-column illustrated cards (not processed
camera thumbnails); filters use compact color swatches. Mirror is an explicit
switch. Camera source selection stays in Settings, not this appearance panel.
Limitations/scope information
is available in tooltips rather than repeated permanent footnotes. Only the
content area scrolls; the header and Mirror control remain visible. The recorder
popover is bounded by its own window and closes on outside click, Escape or its
close button. Closing it keeps its serialized save task mounted so pending
picture edits are not discarded. Opening appearance does not turn the camera on.
The panel defines an opaque local surface instead of inheriting the recorder's
translucent theme token. Recorder/Projects navigation is hidden while it is open
(that navigation lives outside the fixed recorder stacking context), then
restored when it closes. The active source sits above sibling controls. A dimmed
outside-click backdrop separates it from the recorder while leaving the native
titlebar accessible. A matching pointer-transparent scrim dims the header too,
without disabling window actions or dragging. The Color card uses a neutral
thumbnail with a small selected-color swatch instead of a full bright fill.
Entrance motion respects reduced-motion preferences.

Background: Off, Blur, Color and Image. Orientation: Mirror camera. This does not
add sensor rotation or change the circle/landscape/portrait shape controls.

Camera looks: Original, Natural, Warm, Cool, Vivid and Monochrome. Manual controls:
exposure, brightness, contrast, saturation, warmth (-100…100), and sharpness
(0…100). Manual values adjust the selected look; Monochrome stays monochrome.
**Reset camera look** restores Original and zeroes all picture adjustments,
without changing background, mirror, camera source or bubble geometry.

These controls are baked into newly recorded camera media. During recording,
changes affect subsequent camera frames only; existing media is not rewritten.
The screen recording, audio, project timing and editor filters are not changed.
Existing Advanced Camera access policy applies to non-neutral picture settings;
reset to Original remains available.

## Local IPC contract and persistence

`set_camera_zoom({percent})` accepts an integer from 100 through 300 (1×–3×).
It returns `OpResult<u16>` after persisting only the camera zoom preference and
publishing it to the shared camera compositor. Invalid values and write failures
leave the previous zoom unchanged. No Pro gate, camera restart, window resize,
screen/audio change or retroactive edit is involved. `get_status.camera_zoom_percent`
reports the saved value; old preferences default to 100. Zoom crops the center
of the finished camera composition, preserving its pixel dimensions, so both
preview and newly recorded camera media receive identical content zoom.

`set_camera_controls_menu({open, anchorX?})` anchors the shared camera popup to
the camera bubble. The existing recording-toolbar command retains its contract.
Popup resize and outside-click handling use the active parent, not an assumed
recording toolbar. Hiding the bubble closes its attached popup.

`set_camera_picture({picture})` accepts a complete `CameraPicture` snapshot from
`kelios-project`. Missing fields default to neutral for compatibility. Unknown
fields/filter IDs and out-of-range values are rejected. It returns the existing
`OpResult<CameraPicture>` shape (`ok`, `data`, `error`). A successful response
means the preferences write completed and the camera processor was updated.
Failed validation, access checks or persistence leave the previous look active.
`get_status.camera_picture` exposes the accepted snapshot while idle/recording.

The popup serializes writes, coalesces rapid input, retains newer drafts across
older acknowledgements, and restores only the failed draft on an error. The main
window's whole-preference autosaves preserve fields owned by dedicated camera
commands, so an unrelated setting edit does not reset floating camera controls.
Preferences without `camera_picture` load as Original with neutral adjustments.

## Processing boundaries

Segmentation and motion matching always use unmodified camera RGB. A cached
camera-only transform and optional four-neighbour unsharp detail pass process
foreground RGB before alpha composition. Replacement backgrounds are untouched;
Blur uses the original camera image for its background. The neutral path shares
the original pixel buffer. Color curves are compiled from the shared adjustment
math into full-byte-precision tone tables; the fixed-point saturation stage is
tested against that math within one output level. The processor caches repeated
frame/settings pairs. Picture settings invalidate compositor output even when
the camera is paused; mirror and background caches retain their existing roles.

Background Blur uses antialiased area downsampling, three spatial box passes and
smooth upsampling, with strength proportional to image dimensions rather than
a fixed full-resolution pixel radius. The stronger kernel is approximately
4% of the shorter image dimension in Gaussian standard deviation. A person-aware
normalized convolution excludes opaque person pixels and downweights uncertain
edge pixels from the blurred background, reducing face/clothing color halos.
Coverage stays at 16-bit precision through filtering to avoid brightness rims
on soft masks. Pixels with insufficient surrounding background use the spatial
blur fallback; the person alpha and foreground RGB remain unchanged. This
targets a softer defocused look,
not Google Meet's proprietary implementation. It adds no frame history or FPS
cap and does not alter segmentation, mask motion or feathering. Digital zoom
runs after composition (before publication), leaving raw camera and mask input
unchanged; 1× retains the existing no-crop fast path.

No camera restart, inference dependency for background-Off filters, frame queue,
FPS cap or timing change is introduced. Color work still consumes CPU: use the
explicit `camera_picture_timing` ignored test to measure synthetic processing
without opening a camera. Such timings do not establish live capture FPS.

Automated coverage includes validation/serialization, legacy preferences,
cross-window autosave preservation, rapid edits/reset/failure ordering, color
math parity, untouched capture/mask input and replacement backgrounds, neutral
bypass, paused-frame settings, and sharpening bounds. Native popup placement,
native color/image pickers, and actual live recording still need desktop QA.
This feature does not fix the separate whole-person segmentation dropout.

## Developer screenshot pin

Developer controls → Desktop visibility → **Pin Camera Appearance for screenshots**
opens the panel above other windows and disables outside-click dismissal. It
does not require an active camera. While pinned, only this panel's screen-capture
exclusion is overridden to allow screenshots. Turning the toggle off, explicitly
closing the panel, or opening another controls menu restores its previous capture
override. Other windows' privacy settings are untouched. The toggle is initially
Off, session-only, and unavailable in release builds. The existing developer IPC
uses ID `pin-camera-appearance`; no production camera or preference setting is
added.

All developer visibility switches, including **Exclude from screen capture**,
now start Off at native process startup. Consequently, development windows can
appear in screenshots and recordings until their exclusions are explicitly
enabled. This is an intentional development-only default; release builds still
honor their normal requested capture exclusions, regardless of dev overrides.

## Frontend layout verification

Stylesheet hot updates can arrive while an existing window still has an older
compiled layout. Compatibility rules keep the older choice buttons in a dark,
two-column grid during that interval. The current cards and Mirror switch live
in dedicated view components; they still require the matching frontend build.

After changing the layout, run `dx build --web --locked`, then
`node scripts/test-camera-appearance-bundle.mjs`. The latter checks the actual
packaged WASM and linked CSS, not just source files. It also accepts a served URL
such as `http://localhost:1420` to detect a stale development bundle. Run
`node scripts/test-overlay-css-loading.mjs target/dx/kelios-ui/debug/web/public/index.html`
to check packaged stylesheet order and asset availability. These checks do not
establish that an already-open WebView has reloaded, nor replace desktop visual QA.
