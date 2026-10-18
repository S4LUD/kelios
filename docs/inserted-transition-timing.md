# Inserted transition timing

New transitions selected in the editor default to a separate 0.5-second interval:

Clip A plays to its retained end → held A/B endpoint transition → Clip B starts
from its retained beginning. The interval adds to project duration, rather than
consuming either clip. Neither endpoint's source clock advances during the effect.

`ClipTransition.inserted` records this explicitly. Missing/false preserves the
legacy centered-overlap behavior of saved projects. New editor transitions use
inserted timing; restyling retains an existing effect's timing. Removing an inserted transition
closes its interval; changing style at the same duration does not add time again.

The picker targets the cut selected through its timeline marker. There are no
placement/scope/duration controls or extra apply/preview steps. New transitions
default to 0.5 seconds; changing an existing style preserves its effective duration
and speed baseline. Opening the gallery without a valid cut never edits an
arbitrary first cut; samples remain browsable until a cut is selected.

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

The timeline collapses inserted time to a marker at the shared clip edge, using
a presentation-only time map shared by video, audio, captions, guides and input.
Adding/removing/resizing an effect does not stretch cards or refit the timeline.
The playhead holds at the marker while the real playback clock advances through
the effect. Ruler labels show real playback times, including the jump after each
collapsed interval; seeking exactly at a marker starts its transition. Ordinary
empty gaps retain their width. Dragging and snapping use the inverse map and
screen-space distances, not a linear approximation of the longer project clock.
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

Inserted endpoint framing is captured independently at the last retained outgoing
frame and first incoming frame. Zoom/focus is composed before the transition mask,
not applied as a shared live transform during the empty interval. Export likewise
zooms retained clips before padding their endpoint frames. This lets a Swipe
reveal a differently framed incoming image even when both use the same source.
The completed transition temporarily owns presentation over the freeze fallback;
loading, exit and teardown restore normal fallback visibility.

Local regression coverage includes legacy decoding, all-cut insertion/replacement/
removal, short neighbors, caption/audio timing, immutable sources, persistence,
history, held preview endpoints, and synthetic exported duration/pixels. Desktop
WebView/GPU playback still requires manual verification.

Scrubbing uses a latest-target-wins animation-frame queue, cached gesture bounds
and a revision-cached presentation map. Duplicate frame targets do not re-seek;
an in-flight primary decoder seek is allowed to settle before the next target.
Pointer release forces the exact final frame. Scrubbing pauses the logical
playback clock even inside a held transition (where the source is already paused),
and only resumes when the gesture began during playback. Cancellation, project
changes and unmount invalidate queued work. The transition compositor reuses held
endpoint images and skips unchanged composites, invalidating for decoded frames,
filter changes and resize. Offline tests cover these caches; they do not measure
actual desktop pointer latency or GPU performance.
