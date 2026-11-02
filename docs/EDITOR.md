# Editor guide

## Projects and media

Use **Projects → New project** to start without recording. Kelios saves an
Untitled project in Videos/Kelios Recordings and opens Media for import. Rename
it from the centered project title. An empty project can be saved/reopened;
its first timeline content establishes duration. Completely empty timelines
cannot be exported.

Import videos, still images and audio, or use **Import Kelios recording** to
copy supported source tracks from a finalized recording folder. Imported files
become project-owned copies. Normal timeline edits preserve original media.

Drag clip edges to trim. Still images can hold longer; video/audio cannot extend
beyond their available source. Main-video gaps are intentional: preview/export
show the canvas background while independent audio, overlays and captions keep
their own timing. Close gaps explicitly when wanted. Removing the last main-video
clip leaves other independent content usable rather than making the project invalid.

For a still image, right-click its timeline clip → **Fit to captions…** and choose
the first/last captions. **Adjust neighboring edges** trims only overlapping edges
on that media track. Later clips, audio and caption timing stay in place. The action
never removes covered clips or changes linked clips silently; resolve those conflicts
first. This is one normal undoable edit and is also available to the AI assistant.
Touching items on media, audio, caption and narration-guide lanes share the same
4px visual separation (2px per edge). Actual timing gaps and clip durations are unchanged.

## Selection, links and speed

Ctrl-click across tracks to select media, audio, elements and captions.
Right-click a multiple selection for shared Link/Unlink/Delete actions.
Delete is one undoable batch and leaves unselected clip positions intact.

**Link** makes selection and movement preserve member offsets. Edge resizing
changes linked members by the same amount; resizing a section with one main-media
clip moves later main clips and their linked companions together, preserving gaps.
Unlinked lanes keep their timing. Source bounds, negative times or collisions
reject the whole change. **Unlink** before retiming a member independently.
Groups survive save/reopen and Undo/Redo; deleting a member prunes its link.

Whole-track speed and individual clip speed are separate. Newly inserted content
inherits the whole-track rate using retained source durations. Mixed indicates
that placed content disagrees. Returning to 1× restores natural timing when source
metadata remains available; missing historical trims cannot safely be guessed.
Recording-owned audio, camera and drawings follow their recording source map.

Compact tracks changes presentation only. It does not retime clips or affect export.

## Canvas, filters and transitions

Fit shows the complete source; Fill crops proportionally to cover the canvas.
Position controls choose the visible area. Backgrounds include Color, Glass Video
and Image Pattern; imported pattern images do not add timeline clips.
Portrait Camera top/bottom layouts split the frame with an active camera track.

In **9:16 → Fill**, Follow Activity uses recorded Mouse, Typing or Smart metadata.
It cannot reconstruct pointer/caret motion from an ordinary imported MP4. Typing
uses available caret geometry with pointer fallback; no typed text is stored.
Turn following off to adjust the manual crop. Standard portrait Fill suspends
Smart Auto Zoom so its manual crop does not unexpectedly follow the pointer.

Clip and track filters have separate scopes and compose clip first, then track.
Track settings also affect subsequently added clips. Preset definitions are in
`assets/filter-presets-64.json`; preview and export must use the same definitions.

Adjacent main-track images, videos and mixed pairs support transitions. A gap is
not a cut. Transitions blend existing footage around the boundary without adding
time, shifting audio or changing source trims. Settings support one cut or all
eligible cuts in one history step. Saved Erase maps to Overlap; Gauss maps to Blur.
These are Kelios effects, not certified copies of another editor's algorithms.

## Region blur and captions

Use **Elements → Add blur region**, then move/resize the preview rectangle or open
its settings. Trim its element clip for timing. The rectangle follows the composed
video frame; it does not track a moving subject. Captions stay above blur. Blur
is not reliable redaction: use an opaque cover for sensitive information.

Enable **Word highlight → Sync words to audio…** to measure caption words against
the matching spoken-audio track. This uses the optional English caption engine;
multilingual VoxCPM2 synthesis does not make alignment multilingual. Recognition
must match the caption text. Split a caption crossing audio clips before syncing.
Text corrections, changed audio or unsupported edits invalidate measured timing;
plain captions remain until resynced. Silent gaps do not invent active words.

Generated voiceovers use this same explicit sync action. Story sentence guides
are a different feature; see [VoxCPM2](VOXCPM2.md).

## Audio and export

Imported and generated audio share edge trimming and **Edit audio** controls.
**Export audio…** saves the selected clip as a zero-based, 48 kHz stereo PCM16 WAV
with trims, speed, gain, fades and mute applied. It does not add timeline-leading
silence or export a full-track mix. The save dialog suggests Music; video export
suggests Videos. Sources and project state remain unchanged by export.

Unused generated narration assets retire after their final timeline reference
is removed, while Undo/Redo and derived references retain needed files. Imported
audio and original recording stems are preserved. All features are license-free;
external AI providers can still charge for optional requests.

## Maintainer checks

Project migrations, validation, source-clock mapping and atomic edits live in
`crates/kelios-project`; rendering/export is in `crates/kelios-encode`; native
publication and recovery live under `src-tauri/src/app`.

Run `node scripts/test-release-offline.mjs` for source/runtime regressions.
`node scripts/test-empty-project-opening.mjs <built-web-public-directory>` mounts
the real WASM UI with mocked native storage; it requires Playwright and Edge.
Pixel checks include `test-image-transition-render.mjs`,
`test-region-blur-render.mjs` and `test-smooth-blur-render.mjs`.

The opt-in caret diagnostic is
`cargo run --locked -p kelios-capture --features caret-diagnostics --example caret-diagnostics -- 15`.
It observes foreground geometry without recording text; obtain the user's
approval before running it. Diagnostics and test reports belong under ignored
`target/`, not in new per-change documentation files. Real desktop, listening
and packaged-release checks remain separate; see the [release checklist](release-checklist.md).
