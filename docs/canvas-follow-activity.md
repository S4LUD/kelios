# Canvas: Follow Activity

Built into **Canvas → 9:16 → Fill**. There is no global Settings switch or separate tool. Choose Off (default), Mouse, Typing, or Smart. The choice is saved with the project and participates in undo/redo.

- Mouse follows recorded pointer movement/clicks, not the live mouse.
- Typing follows recorded caret positions where the application/platform exposed them. Otherwise it uses recorded typing-pointer positions; these may not match the actual caret.
- Smart prioritizes recent typing, then the latest pointer activity. It holds its position while idle.
- The crop starts following when activity leaves an inner dead zone. During continuous movement it tracks each recorded position, including reversals, instead of repeatedly waiting and recentering. After a gap longer than one third of a second on an axis, its idle dead zone applies again; stationary samples do not keep following active. It does not add zoom, alter playback speed, extend duration, or split/retime any track.

## Availability and limitations

This feature targets original Kelios recording clips retaining their recorded interaction metadata. Unsupported choices are disabled with an explanation in Canvas. Importing a normal MP4 does not reconstruct pointer/caret data. Older recordings without typing metadata cannot gain it retroactively. No typed text is read or stored by this feature.

Following runs only in portrait Fill. Fit and other canvas ratios use normal framing; the selected follow mode is retained for returning to portrait Fill. Off restores the saved manual position. Manual position sliders are disabled while following; turn it off to edit them. Other imported clips keep that manual framing, with a smooth framing handoff during a transition.

Smart Zoom is temporarily suspended while Follow Activity controls framing. Its saved settings are not removed and resume when following is off or the canvas leaves portrait Fill. Existing per-clip scale/position are accounted for, but an explicit crop or an overlay can still hide a target: following cannot reveal content removed by another edit.

## Preview, persistence and export

A smoothed, event-driven plan stores crop trajectories in recording-source time, not wall-clock time. Every recorded event is considered at its original timestamp; there is no fixed-rate motion-sampling grid, duration-based downsampling or additional preview FPS cap. The exponential trajectory is evaluated at each requested playback time, including high-refresh displays. Smoothing and the dead zone remain intentional camera behavior, not throttles. Cuts, trims, whole-track speed, backward seeks and replay map to the same saved plan. Padding changes regenerate the plan for the new visible area. The project metadata safety budget remains bounded independently of rendering frequency.

Schema 27 stores continuous trajectories. Algorithm version 4 follows relative pointer motion while active and cancels unfinished old-target travel on meaningful direction reversals, including at clipped edges. Reversals start from the current crop without teleporting; a small spatial tolerance filters jitter and accumulates slow turns. Typing/caret targets remain absolute. Existing enabled version-1/2/3 plans upgrade on reopening when their original activity metadata is available; changing the mode also regenerates the plan. Without that metadata, the saved legacy trajectory is preserved rather than guessed. Older projects without a plan default to Off.

Whole-track speed maps the project clock back to the same saved source trajectory. At 3×, motion and smoothing naturally run three times faster in wall-clock time; there is no independent framing timer, FPS cap or extra latency. Regression coverage checks actual crop direction after reversals at 1×/3×, not just target changes.

Panning uses CSS translation rather than moving layout offsets each frame; Off, Fit and unmount clear the translation.

Preview runs synchronously from the existing playback/layout clock, without an extra animation loop, media decoder or seek. Export uses the same project-time positions at the project's export frame rate. Per-frame crop coordinates use FFmpeg's documented [crop commands](https://ffmpeg.org/ffmpeg-filters.html#crop) through [sendcmd](https://ffmpeg.org/ffmpeg-filters.html#sendcmd_002c-asendcmd). Export motion files are limited to 10 million frames / 128 MiB and support cancellation; larger jobs fail with a clear instruction to shorten the range or disable following.

## Regression coverage

Project tests cover mode priority, idle holds, jitter, non-anticipatory movement, metadata/dimension validation, trims/speed, imported isolation, persistence, Smart Zoom restoration, padding and transition continuity. Reversal checks sample the actual trajectory at 240 Hz in both directions and at 1×/3×, including clipped edges and accumulated small turns. Synthetic FFmpeg exports verify actual red/blue activity-following crops, unaffected imported clips, identical audio against an Off baseline at 1×/2×/3×, and unchanged source bytes. `scripts/test-canvas-follow.mjs` executes the preview runtime with synthetic DOM state, including seek/replay, 3× source mapping, Off/Fit, stale-owner and unmount cleanup checks. Desktop/GPU visual validation is separate and is not established by these tests.
