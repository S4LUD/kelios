# Whole-track speed and newly inserted content

The project now stores `timeline_speed_milli` separately from individual clip
rates. Whole-track speed edits update it; per-clip edits do not. Newly inserted
audio, overlay video, stills, text/elements, appended main-track footage, and
imported recording stems inherit that whole-track rate while preserving their
original source duration. Placement is still chosen in the visible timeline.

Caption-generated speech is budgeted in baseline source time, then placed at
the current whole-track rate in the visible caption window. This prevents both
missing speed inheritance and applying the speed twice to already-fitted audio.

Whole-track changes resolve independent clips and caption timing from one
pre-edit snapshot against the final main-track clock for placement, with clip
durations resolved from their source ranges at the requested absolute rate.
The control displays Mixed if other placed content disagrees with the main
video's rate, so a reset cannot be silently skipped. This includes content
extending beyond the last video clip, audio fades, and active element animation
timing. Recorded camera/audio/drawing sidecars still use the shared recording
source mapping. Transition intervals retain their existing frame-aligned speed
retiming. Source-clock Smart Zoom events and overrides are not retimed twice.

Preview and export use the same source-duration/timeline-duration ratio, so
returning from 3x to 1x restores natural playback for content inserted at 3x.
Original asset files and durations are never rewritten. Edits remain transactional
and undoable through the existing project edit/history pipeline.

Older manifests without the new optional field infer a uniform main-track rate
(otherwise 1x). Their saved clip timings are not heuristically repaired on load.
An explicit whole-track speed edit restores rates from the retained source
durations, including previously stretched content. If an older project has
already lost its correct source-duration metadata, reinserting that media is
needed; the original intended trim cannot safely be guessed.

Automated coverage includes every supported speed, repeated resets, all imported
media types, recording sidecars, appended stills/footage, captions and generated
voice, fades, active animations, centered effects and legacy inserted transitions, source-time zoom corrections,
legacy loading, and persistence. Live desktop playback/listening remains manual QA.
