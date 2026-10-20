# Portrait camera layouts

In Canvas, choose **9:16**, then **Camera top** or **Camera bottom** under
Portrait layout. The visible camera fills half the output and the main video
fills the other half. Both are center-cropped, without stretching. A hidden,
transparent, absent, or inactive camera leaves the full canvas to the main video.
Camera clip intervals use their existing timeline and source-speed mapping.

This is opt-in. Existing projects load in Standard. Selecting Standard restores
saved Fit/Fill, padding, background, Follow Activity and camera placement settings.
Switching away from 9:16 also renders the normal canvas; the portrait layout choice
is retained for returning to 9:16. Custom camera masks and positioning are ignored
only while using a split layout. Follow Activity is suspended, not deleted or
regenerated. The existing Smart Zoom setting is unchanged.

The layout never edits tracks, transitions, source durations, imported audio,
annotations, or original media. Main-video overlays remain attached to the main
video. Preview uses the existing playback clock and camera boundary updates;
export composes the split at the final canvas stage, after main-video effects.
There is no added time, playback timer or FPS cap.

Schema 28 adds an optional `output_canvas.reels` field, defaulting to `standard`.
Versions 2–27 upgrade in memory through the existing decoder. Layout edits use
the regular revision-safe mutation queue and undo/redo history.

Verification covers legacy round trips, mode restoration, half-open camera
boundaries, hidden/transparent/no-camera fallback, unchanged saved follow plans,
portrait-only controls and camera playback attributes. Synthetic rendered exports
check both camera positions, camera gaps, 1×/3× playback, output dimensions,
duration, sample-identical imported audio, and unchanged source media. Desktop
WebView rendering and real camera devices still require manual visual QA.
