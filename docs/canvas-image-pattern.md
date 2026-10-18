# Canvas image patterns

Canvas supports Color, Glass Video, and Image Pattern. Patterns repeat a small
logo behind the foreground video; they do not add clips, change timing, or affect
audio. The color picker supplies the opaque base beneath transparent logos.
First import defaults this base to black. Replacing/resizing a logo retains it.

## Images and layout

- PNG, JPG/JPEG, WebP, and BMP; one still image at a time.
- Maximum 16 MB; each dimension must be 16–4096 pixels.
- Square 512 × 512 input is recommended, not mandatory. Import decodes the first
  frame into a project-owned 512 × 512 PNG. Rectangular images are contained with
  transparent padding, never stretched. PNG/WebP alpha is preserved.
- Logo size is 5–30% of the shorter canvas side (default 12%). Spacing is
  0–100% of logo size (default 50%). Both preview and export use an integer cell:
  `logo = max(2, floor(shortSide * size / 100))`,
  `cell = logo + floor(logo * spacing / 100)`. Each logo is centered in its cell;
  the grid starts at the canvas top-left and clips at the canvas edges.

## Persistence and ownership

Schema 24 adds optional `canvas_pattern` (image asset ID, size, spacing) and the
`image_pattern` background mode. Schema 23 and earlier load with no pattern;
existing color/glass settings and transition timing remain unchanged. Validation
rejects missing/non-image references and out-of-range values transactionally.

Import uses a uniquely owned project subdirectory, bounded decoding, and the
existing revision check, mutation lock, persistence and undo history. Failed
staging/persistence removes only the newly created file and directory. Replacement
creates an immutable version; remove/switch/undo do not delete prior images.
The original selected file is never modified or needed after successful import.
Pattern assets count as in-use even without a timeline clip. Portable Brand
Presets do not embed project images; capture reports this explicitly rather than
saving a dangling image reference.

## Rendering and verification

Preview decodes one image and redraws only on resize or background edits, using
a repeated canvas tile. It has no RAF loop, media decoder, or playback clock.
Image-load generations reject stale completions; replacement retains the last
valid image until decoding finishes. Glass processing ignores pattern mode.
Export rasterizes one reusable background PNG at output resolution, then places
the unchanged foreground over it. Missing/corrupt assets fail with an error,
not a silently blank export. Source bytes and video/audio timing stay intact.

Tests cover schema compatibility, edit validation, geometry, alpha, normalization,
immutable versions, failed-import rollback, save/reopen, static preview lifecycle,
draft/undo handling, replacements, and real FFmpeg exports at two aspect ratios.
Fixtures are synthetic temporary files; no desktop app, real project, or device
is launched. Visual desktop QA remains required for final appearance.
