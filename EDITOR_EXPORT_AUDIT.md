# Editor/export audit fixes — October 8, 2026

## Fixed and covered by automated tests

- Canvas aspect ratios and padding now enlarge the output frame instead of
  downscaling the video. A 1920x1080 source in portrait uses 1920x3414 before
  padding. The final composition uses padding only, without a second resampling
  pass. Explicit Standard/High export resolution limits still apply to the video.
  Tests cover all aspect ratios at every padding level and pixel comparisons for
  nine real Source/Square/Portrait exports. Larger output dimensions and file-size
  implications are disclosed in Canvas and the export dialog. Small on-screen
  previews still necessarily have fewer display pixels than the full-size video.
- Older combined-recording caches use schema migration before validation;
  reopening preserves cuts, speed, and visual edits instead of discarding them.
- Legacy camera clips without composition metadata use one shared, deterministic
  preview/export placement. Circle masks remain visible and correctly cropped.
- Element rotation computes bounds from the rotation angle, not image dimensions.
  Width-based sizing and transparent crop/padding preserve the preview anchor;
  preview no longer silently caps scale at 100%.
- Drawings follow the primary clip's crop, position, scale, and opacity, including
  different settings across cuts without a new recording-time drawing snapshot.
  Alpha is blended in RGB before final video encoding.
- Cursor/click overlays render above elements, camera, and drawings, but below
  captions. Their pixel sizes scale from source resolution to export resolution.
  Click-only interaction metadata no longer suppresses click feedback.
- Audio gain is not implicitly normalized by the export mixer. Mono sources are
  explicitly duplicated into stereo to match browser speaker upmix. The preview
  uses reusable Web Audio gain nodes, including >100% gain, with teardown on
  project changes and editor exit. Initialization/resume failures report errors.
- Sped-up compressed audio regenerates timestamps from sample positions before
  delay and final trimming; an existing audio stream is no longer sufficient
  evidence of audible content—the regression checks the signal itself.
- Imported videos carry companion audio metadata, including older imports
  repaired in memory on load. Preview and export derive audio from the owning
  video clip, so cuts/moves/speed cannot orphan or desynchronize its soundtrack.
  Gain/mute/fade edits are available when that clip is selected in Audio.
- Grain/vignette textures are calculated once per source size/intensity, reused
  across frames, and blended with built-in optimized modes. The GPU uses the
  corresponding quantized factors. Sources remain untouched.
- Image-first timelines (including removal of the original video clip) retain
  the recording's reference framing/resolution. Still images need no fabricated
  container duration; playback preserves their current playhead instead of
  restarting at zero. Their layout also refreshes when loaded/resized.

## Verification performed

- Full workspace test suite, native checks, and frontend builds.
- Real exported pixels: legacy camera, rotated tips, element width/crop, drawing
  transforms across a cut, and cursor visibility above an opaque element.
- Real audio: delayed imported video sound after speed changes, >100% gain,
  non-normalized summing, and equal gain for mono voice plus stereo music.
- Ten-minute H.264/AAC timeline exported at 2×, retaining end captions and sound.
- A **1,244,162,538-byte raw-video MOV** was streamed into an MP4 export with all
  enhancement controls enabled, Auto-Zoom/click/cursor effects, camera, rotated
  element, drawings, captions, square canvas/background/padding, and audio.
  Duration and end-frame/audio decoding were checked; source size was unchanged.
  This exercises large-file streaming, not every large compressed-recording codec.
  Run explicitly with:
  `cargo test -p kelios-encode streams_a_gigabyte_source -- --ignored --nocapture --test-threads=1`.

## Manual release acceptance — closed October 9, 2026

No connected browser was available through the browser-testing skill. The user
subsequently reported the listed scenarios working as expected and explicitly
confirmed testing the release build. Existing-editor native GPU/audio/desktop
acceptance is **passed — user-verified manual testing**. The exact build,
hardware/WebView2 versions, and comparison artifacts were not supplied; this
does not claim independent agent verification or universal device coverage.

Regression scope to repeat after relevant implementation changes: compare paused and playing preview against the same exported
frames in a release desktop build. Cover mixed mono/stereo sources, gain, mute,
fades, seeking, project switching, all three caption styles, source/portrait/
square layouts, and the actual long recordings used by creators. Normal codec
compression and pixel rounding are expected; missing layers or changed layout,
gain, or timing are not.

Intentional behavior: Enhance applies to the primary video track, not camera or
overlays; captions must be enabled; transitions remain disabled. A timed
transcript imported for editing is not automatically an enabled caption layer.
