# Inserted transition timing

New transitions selected in the editor default to a separate one-second interval:

Clip A plays to its retained end → held A/B endpoint transition → Clip B starts
from its retained beginning. The interval adds to project duration, rather than
consuming either clip. Neither endpoint's source clock advances during the effect.

`ClipTransition.inserted` records this explicitly. Missing/false preserves the
legacy centered-overlap behavior of saved projects. Selecting a style in the
editor creates/replaces it with inserted timing. Removing an inserted transition
closes its interval; changing style at the same duration does not add time again.

Whole-track speed retimes both clips and transition intervals: at 2× a one-second
transition lasts half a second; at 0.5× it lasts two seconds. A persisted optional
1× baseline prevents cumulative rounding across speed changes and reloads. Old
projects derive that baseline from the outgoing clip's current speed on first use.
Individual clip-speed edits leave transition duration unchanged. Durations remain
frame-aligned and subject to existing minimum/maximum limits. Preview and export
consume the same effective duration; the playhead preserves progress within a
resized transition.

Insertion ripples later placed media, captions and timeline-owned zoom metadata.
Media crossing the insertion point is split without consuming source samples,
leaving silence in audio during the interval. Original recording metadata remains
on its source clock. Undo/redo restores complete project snapshots.

The timeline displays inserted time as adjoining halves of the existing clip
cards on video and aligned audio lanes, with a small marker on their shared edge.
No separate transition card, spacer or extra filmstrip is rendered. Applied
markers change from a plus to the selected effect sample when applied; hover or
keyboard focus animates that sample unless reduced motion is enabled. One shared
renderer serves all timeline samples and is released with the timeline. Only display
bounds change; actual project times and source ranges remain unchanged. Short
timeline cards show fewer normal-aspect thumbnail tiles rather than squeezing
six images into a narrow width; resize reuses cached pixels. Preview preloads held
endpoint frames, advances the timeline while the source clocks are paused, and
keeps the incoming frame visible until the primary video slot hands off. Export
pads the same endpoints and overlaps only those pads, producing the added time.

Local regression coverage includes legacy decoding, all-cut insertion/replacement/
removal, short neighbors, caption/audio timing, immutable sources, persistence,
history, held preview endpoints, and synthetic exported duration/pixels. Desktop
WebView/GPU playback still requires manual verification.
