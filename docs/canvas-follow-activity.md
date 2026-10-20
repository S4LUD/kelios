# Canvas: Follow Activity

Built into **Canvas → 9:16 → Fill**. There is no global Settings switch or separate tool. Choose Off (default), Mouse, Typing, or Smart. The choice is saved with the project and participates in undo/redo.

- Mouse follows recorded pointer movement/clicks, not the live mouse.
- Typing follows recorded caret positions where the application/platform exposed them. Otherwise it uses recorded typing-pointer positions; these may not match the actual caret.
- Smart prioritizes recent typing, then the latest pointer activity. It holds its position while idle.
- The crop starts following when activity leaves an inner dead zone. During continuous movement it tracks each recorded position, including reversals, instead of repeatedly waiting and recentering. After a gap longer than one third of a second on an axis, its idle dead zone applies again; stationary samples do not keep following active. It does not add zoom, alter playback speed, extend duration, or split/retime any track.

## Availability and limitations

This feature targets original Kelios recording clips retaining their recorded interaction metadata. Unsupported choices are disabled with an explanation in Canvas. Importing a normal MP4 does not reconstruct pointer/caret data. Older recordings without typing metadata cannot gain it retroactively. No typed text is read or stored by this feature.

New Windows recordings also try a background UI Automation geometry fallback when
the native caret is unavailable; unsupported applications still use recorded
pointer positions. Smart/Typing controls distinguish missing, partial and absent
typing metadata. See [caret detection and limitations](smart-auto-zoom-caret-follow.md).

Following runs only in portrait Fill. Fit and other canvas ratios use normal framing; the selected follow mode is retained for returning to portrait Fill. Off restores the saved manual position. Manual position sliders are disabled while following; turn it off to edit them. Other imported clips keep that manual framing, with a smooth framing handoff during a transition.

In Standard portrait Fill, these controls own automatic camera motion. Smart Auto Zoom stays suspended even when Follow Activity is Off, so Off keeps the saved manual crop stationary rather than silently resuming mouse-driven zoom. Zoom settings are not removed and resume when the canvas leaves Standard portrait Fill (for example, switching to Fit or another ratio). Existing per-clip scale/position are preserved. An explicit crop or an overlay can still hide a target: following cannot reveal content removed by another edit. This policy does not change the separate portrait camera split layouts.

## Preview, persistence and export

Off is also checked with an enabled, moving Smart Auto Zoom plan still saved:
reload and 3× speed retain a fixed crop, while Fit and other canvas ratios restore
the saved zoom. Synthetic 1×/3× exports must match the pixels and decoded audio
of a manual no-zoom baseline without changing any original media.

A smoothed, event-driven plan stores crop trajectories in recording-source time, not wall-clock time. Every recorded event is considered at its original timestamp; there is no fixed-rate motion-sampling grid, duration-based downsampling or additional preview FPS cap. The exponential trajectory is evaluated at each requested playback time, including high-refresh displays. Smoothing and the dead zone remain intentional camera behavior, not throttles. Cuts, trims, whole-track speed, backward seeks and replay map to the same saved plan. Padding changes regenerate the plan for the new visible area. The project metadata safety budget remains bounded independently of rendering frequency.

Schema 28 stores continuous trajectories (introduced in schema 27). Algorithm version 7 retains relative-pointer reversal handling from version 4, the repeated-anchor repair from version 5, and estimated motion across eligible repaired typing gaps from version 6. It removes the startup-delay cutoff that incorrectly disabled repair when usable caret geometry arrived within 500 ms of typing starting. Reversals start from the current crop without teleporting; a small spatial tolerance filters jitter and accumulates slow turns. Typing/caret targets remain absolute. Existing enabled version-1/2/3/4/5/6 plans upgrade on reopening when their original activity metadata is available; changing the mode also regenerates the plan. Without that metadata, the saved legacy trajectory is preserved rather than guessed. Older projects without a plan default to Off.

### Repeated caret-anchor repair

Some recordings contain a stationary internal caret anchor interrupted by brief
usable insertion positions, followed 16–32 ms later by a return to the anchor.
This can make the camera repeatedly start moving and then reverse.

Repair is limited to a specific metadata signature within one typing burst:
at least eight identical anchor samples, at least 80% anchor dominance, and at
least three distinct positions
above the anchor that return to it within 100 ms. Both sides of each excursion
must be within that window. Normal horizontal movement, isolated spikes and
ordinary wraps do not alone qualify. An explicit click/pointer-down or a gap
longer than the existing 800 ms activity window ends the episode.
The first usable position may arrive at any time within the burst; no minimum
startup delay is required. This keeps repair independent of typing speed.

For a matching episode, the planner holds the latest usable caret instead of
retargeting to that anchor. The ignored geometry still counts as typing activity,
so Smart does not switch to the parked mouse mid-sentence. Other caret locations,
wraps and reversals remain event-driven. Mouse-only mode is unchanged. This is
best-effort corruption handling, not reconstruction of missing caret movement;
unusual intentional navigation with the same signature can be indistinguishable.
All source metadata is retained unchanged. No FPS cap or new playback timer is
introduced, and preview/export use the same regenerated source-time plan.

### Estimated motion between sparse caret samples

For an already identified repaired-anchor episode, version 6 may interpolate a
moving target between usable caret samples on the same line. This is an estimate
of missing positions, not recovered caret data. The interval must contain rejected
anchor samples and continuing recorded typing activity, with no activity gap over
800 ms, click/pointer-down, vertical line change or intervening direction reversal.
The planner does not anticipate a known reversal from the preceding typing run.
It never starts a ramp before the first usable sample, interpolates a wrap, or
extrapolates beyond the last sample. Clean recordings and Mouse-only mode retain
their existing behavior. The crop still cannot pan beyond the source edges.

The camera follows each linear target ramp with the exact first-order response
using the existing 250 ms smoothing constant. It is evaluated at every requested
source time, not generated as a per-frame keyframe grid. Boundary positions are
recomputed so ramps and held-target tails meet without jumps or velocity restarts.
The saved `caret_ramp_starts` list identifies segment boundaries; missing lists
default to empty for legacy plans. Validation rejects invalid, duplicate, unsorted
or discontinuous ramp references. Rust export and JavaScript preview implement
the same equation and source-clock mapping, including 1×/3× and backward seeks.

Rejected anchor events still count as typing activity for both Smart priority
and the caret axis's active state. This prevents the old one-third-second idle
dead zone from restarting between usable positions during continued typing.
True pauses and explicit focus changes still end the repair/interpolation span.

The optional read-only inspection command compares a saved and regenerated plan
without opening media or writing the project:

```text
cargo run --locked -p kelios-project --example inspect-canvas-follow -- path/to/project.json
```

Whole-track speed maps the project clock back to the same saved source trajectory. At 3×, motion and smoothing naturally run three times faster in wall-clock time; there is no independent framing timer, FPS cap or extra latency. Regression coverage checks actual crop direction after reversals at 1×/3×, not just target changes.

Panning uses CSS translation rather than moving layout offsets each frame; Off, Fit and unmount clear the translation.

Preview runs synchronously from the existing playback/layout clock, without an extra animation loop, media decoder or seek. Export uses the same project-time positions at the project's export frame rate. Per-frame crop coordinates use FFmpeg's documented [crop commands](https://ffmpeg.org/ffmpeg-filters.html#crop) through [sendcmd](https://ffmpeg.org/ffmpeg-filters.html#sendcmd_002c-asendcmd). Export motion files are limited to 10 million frames / 128 MiB and support cancellation; larger jobs fail with a clear instruction to shorten the range or disable following.

## Regression coverage

Project tests cover mode priority, idle holds, jitter, non-anticipatory movement, metadata/dimension validation, trims/speed, imported isolation, persistence, Smart Zoom restoration, padding and transition continuity. Reversal checks sample the actual trajectory at 240 Hz in both directions and at 1×/3×, including clipped edges and accumulated small turns. Synthetic FFmpeg exports verify actual red/blue activity-following crops, unaffected imported clips, identical audio against an Off baseline at 1×/2×/3×, and unchanged source bytes. `scripts/test-canvas-follow.mjs` executes the preview runtime with synthetic DOM state, including seek/replay, 3× source mapping, Off/Fit, stale-owner and unmount cleanup checks. Desktop/GPU visual validation is separate and is not established by these tests.
