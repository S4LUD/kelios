# Duration-preserving video transitions

## Current model (schema 23)

New editor transitions are centered effects over existing footage, defaulting to
2 seconds at 1×. They do not insert a playback interval. The active source keeps
playing on each side of the cut; None remains an immediate hard cut. A transition
does not shift clip starts, change source trims/rates, shorten imported audio,
move independent layers, or alter project duration. Whole-track speed scales the
effect window alongside the footage. Short neighbors bound the window to the
existing frame-aligned limits, so neighboring windows cannot overlap.

Preview and export use the same before/after frame counts. The active clip runs
normally. When the other clip has no retained frames on that side of the cut,
its nearest retained edge frame is extended only for the composite; this is not
an added frozen-video interval. Export's temporary edge padding is canceled by
equal xfade overlap and does not add output frames or change the audio clock.
No unretained source footage is exposed. Effects still render at the project FPS
in export and the available animation-frame cadence in preview, without a
separate transition FPS cap.

Schema-22-and-earlier marked inserted holds convert in memory when decoded.
Only explicitly recorded hold intervals close, working from right to left.
Styles and durations/baselines are retained where the new neighboring bounds
permit; a cut too short for any valid window falls back to None. Recording-linked
lanes/cues follow the removed artificial time; independently positioned media,
audio, elements and manual cues remain fixed. Ordinary gaps are never guessed
away. Source files/assets remain untouched, and decoding does not write the
manifest. The upgraded schema is persisted through the normal authorized save
path. Restyling an already-open older held effect also converts that cut. A
schema-23 save/reload does not migrate twice. Invalid/incompatible layouts fail
validation rather than publishing or writing a partial conversion.

The old inserted flag/rendering path remains readable for explicit compatibility
snapshots; the editor no longer creates inserted transitions. Earlier unintended
splits/gaps on independent layers are not automatically merged, because those
cannot safely be distinguished from deliberate user edits.

Regression coverage includes ten splits with different effects retaining every
lane's timing, schema conversion/idempotence/tiny clips/ordinary gaps, active
preview source motion on both sides of the cut, and synthetic exports. A ten-cut
22-second project exports at 22 seconds. Moving-image pixels within a Swipe match
the corresponding unretimed baseline, and decoded imported-audio samples match
the baseline export byte-for-byte. Desktop WebView/GPU playback remains manual QA.

### Preview decoder readiness

The compositor borrows ready editor video slots by clip ID/source URL and never
seeks, plays, pauses, or releases those borrowed media elements. Live frame/time
changes invalidate cached composites. Owned helper decoders prewarm fixed trim
edges, not a new playhead position on every pre-effect frame. A pending seek is
issued once and must settle before another request; a completed playing seek is
allowed to draw before further correction. Shader setup and usable edge-frame
composition happen during preloading, not first at the transition boundary.

Previously, paused preloading followed the moving playhead with a 1ms seek
threshold, and the compositor waited for both decoders to stop seeking. Slow
decoders could therefore spend the entire effect chasing targets without ever
drawing. Tests now simulate asynchronous seeks rather than treating a currentTime
assignment as immediately drawable. They verify fixed preload targets, use of
live slots, actual effect draw calls after delayed seeks, and no transport changes
to borrowed media on teardown.

If a decoder briefly loses readiness after a valid frame was drawn, cached
endpoint pixels remain available while effect progress continues. New-model
effects never cover the running video with the centered loading overlay. A
genuinely cold, unprepared effect leaves the ordinary video visible until both
inputs have a valid frame; it does not stop playback, add time, or permanently
skip rendering after those frames become available. Invalid sources and shader
failures still report errors rather than masquerading as successful effects.

## Historical inserted model (schema 22 and earlier)

Before schema 23, transitions selected in the editor used a separate held interval:

Clip A plays to its retained end → held A/B endpoint transition → Clip B starts
from its retained beginning. The interval extends the main video timing rather
than consuming either clip. The project end still includes independent audio or
other content that extends beyond the video. Neither endpoint's source clock
advances during the effect.

`ClipTransition.inserted` records this explicitly. Missing/false preserves the
centered-overlap behavior of saved projects. The earlier editor used
inserted timing; removing an inserted transition
closes its interval; changing style at the same duration does not add time again.

The picker targets the cut selected through its timeline marker. There are no
placement/scope/duration controls or extra apply/preview steps. New transitions
default to 2 seconds at 1×; changing an existing style preserves its effective duration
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

Insertion ripples only the main video and capture-linked camera, microphone,
system-audio, and annotation lanes, plus the existing caption/timeline-owned zoom
metadata. Capture-linked media crossing the insertion point is split without
consuming source samples, leaving silence in recording audio during the hold.
Original recording metadata remains on its source clock.

Independent layers (imported audio, overlay video/images, text/shapes/elements,
sound effects, and generated-voice lanes) are not split, shifted, stretched, or
trimmed when a transition is added, restyled, resized, or removed. Audio spanning
the cut continues across the held video frames at its existing rate. Content
placed inside a hold also survives its removal. The same lane policy applies
when resizing a hold for whole-track speed; the separate whole-track speed edit
still retimes independent content normally. Explicit timeline-range deletion
retains its all-lane ripple behavior.

Undo/redo restores complete project snapshots. Existing saved splits/gaps are
not guessed away on load: they may be intentional edits. Undo the offending edit
where available, or manually restore affected independent clips.

The timeline collapses inserted time to a marker at the shared clip edge, using
a presentation-only time map shared by video, audio, captions, guides and input.
Adding/removing/resizing an effect does not stretch cards or refit the timeline.
The playhead holds at the marker while the real playback clock advances through
the effect. Ruler labels show real playback times, including the jump after each
collapsed interval; seeking exactly at a marker starts its transition. Ordinary
audio spanning the hold retains its actual duration, and may end before the now
longer video. Its waveform uses separate source-trimmed paths for the visible
portions before/after each hold, with shared drawing density and mapped peak
positions rather than uniformly squeezing the entire source envelope. Samples
played inside the collapsed interval have no horizontal width; they are not
deleted from playback or export. Zero-width spans do not gain a fake waveform.
Ordinary empty gaps retain their width. Dragging and snapping use the inverse map and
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
removal, all transition styles, independent-layer isolation, content placed inside
holds, long audio tails, retained manual splits, speed, explicit range deletion,
short neighbors, caption/audio timing, immutable sources, persistence,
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
