# Video region blur

Elements → Add blur region creates a three-second (or remaining timeline length)
element at the playhead. Drag its preview rectangle to move, use its corner to
resize width/height independently, or double-click/right-click for settings.
Settings expose horizontal/vertical position, width, height and blur strength.
Trim and move its element-track clip for timing; duplicate/delete and undo/redo
use existing element history. Muting its track disables the effect.

The rectangle stays fixed relative to the composed video frame. It does not
track a face or moving subject. Blur is not guaranteed anonymization: cover
sensitive material with an opaque shape and inspect the exported video before
sharing. Captions are drawn after blur and remain sharp.
Canvas framing transforms the video and its blur regions together, like other
elements; these are not independently positioned output-canvas masks.

## Local command and project contract

The existing local Tauri `create_editor_element` command accepts kind `blur`.
Creation now also requires the native-owned `expectedRevision` and a trusted
editor caller; stale requests fail before writing files. The UI pins the owner
project/session across its edit-queue wait and refreshes the current revision
only within that same session. Other arguments/response, mutation lock, disk
persistence and history flow are unchanged. No external service, HTTP API,
upload, model or pack is involved.
An ordinary portable SVG asset identifies the timeline clip; it is not the
source of blurred pixels. `visual.region_blur` stores `height_milli` (1–1000)
and `strength_percent` (1–100); width uses `visual.scale_milli` (1–1000).
Position is relative to frame center in thousandths, clamped inside the frame
by the shared `blur_rect_milli` helper. `PatchElementVisual.region_blur` updates
the effect without replacing unrelated visual fields. Crop, rotation, opacity,
masking, and entrance/exit animations are not supported on blur clips and are
rejected by project validation rather than rendering differently between paths.

Schema 29 adds the effect; older projects upgrade with no blur by default.
Older Kelios versions must reject schema 29 rather than silently omitting blur.

## Rendering and qualification

Preview uses a rectangular CSS backdrop blur over the WebView's composed frame.
Its sigma uses container-width units from the preview content container, so it
scales on resize and cannot silently become zero when a JS sizing variable is
missing or replaced during a render.
The standard `backdrop-filter` declaration must remain in the **processed** CSS.
Putting its `-webkit-` alias last in the same rule caused the asset processor
to retain only that alias; Windows WebView2 ignores it and painted a transparent,
unblurred rectangle. The preview rule now uses the standard property alone.
While a region is mounted, native video-under-WebView presentation is disabled:
CSS cannot sample that separate native surface. Unsupported CSS backdrop blur
falls back to an opaque region, not a transparent hole. The full WebView path
can cost more GPU/CPU time. Strength is resolution-scaled: Gaussian sigma equals
video frame width × strength / 5000. Export uses full-frame Gaussian blur before
cropping the region to avoid sampling seams; multiple regions compose in track
order. Captions are not blurred. Timing is half-open: start ≤ time < end.

`scripts/test-region-blur-render.mjs` is an optional real-browser pixel check
for missing sizing variables, preview resize, and a decoded MP4. It requires
Playwright, pngjs, FFmpeg and installed Edge. Pass a generated `06-preview*.css`
path as its argument to exercise the actual processed stylesheet too.
`test-editor-css-loading.mjs <generated-index.html>` also rejects a packaged
stylesheet missing the standard declaration. `KELIOS_PLAYWRIGHT_MODULE` and
`KELIOS_PNGJS_MODULE` can point to isolated test dependencies. The sibling
`test-info-layout-render.mjs` checks help rows at 280/360/500px and confirms
opening help does not toggle the caption checkbox. Neither test reads projects,
camera frames or user recordings. Diagnostic images stay in ignored `target/ui-qa`.

Automated tests cover geometry, invalid-value rollback, migration/serialization,
timeline trim/move/duplicate/delete, and actual FFmpeg inside/outside pixels,
start/end boundaries, track muting and unchanged source bytes. Source checks
guard settings, CSS fallback, native-video handoff and export ordering. Live
WebView pointer/keyboard, overlapping-region rendering, portrait/reels layouts,
and release-hardware profiling still need visual qualification; source/FFmpeg
tests alone do not certify those behaviors.
