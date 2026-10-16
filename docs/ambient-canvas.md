# Canvas backgrounds

Project schema 22 adds `output_canvas.ambient`:

```json
{"mode":"blurred_video","blur_percent":40,"dim_percent":25}
```

The UI offers Color and Glass Video (frosted glass). The `blurred_video` saved tag
is unchanged for compatibility. The persisted legacy
`video_fill` tag remains readable and renders with the same glass treatment.
Glass strength (`blur_percent`) and dimming are integers 0–100.
Old projects migrate with `color`, preserving their RGB background and padding.
Unknown modes, future schemas and out-of-range edits are rejected. The existing
color/aspect/padding patch preserves ambient settings.

`SetCanvasAmbient { settings }` updates only this field through the normal atomic
edit/revision/history path. Source files, timing and audio routes are unchanged.

Preview reuses the decoded foreground or filtered/transition presentation frame.
It does not play a duplicate video. Export splits the processed main-video stream
after transitions/zoom and before camera, elements, drawings, pointer and captions.
The ambient branch is center-covered, optionally blurred, dimmed, and placed behind
the foreground. No overlays or audio are duplicated. No extra branch is needed if
the canvas has no additional space. Video-fill gaps use black when no main video
frame exists; Color mode continues to use the selected RGB background.

Glass diffusion sigma is `min(canvas_width, canvas_height) * blur_percent / 100 * 0.012`.
A white sheen fades vertically from 10% to 2.5% opacity, multiplied by glass
strength, before dimming. Zero strength disables diffusion and sheen. Framing
never changes. Mode switching crossfades only the backdrop. The Color and Glass
Video settings stay mounted as two horizontally sliding pages in a clipped
viewport sized to the active page; inactive controls are inert and contribute no
layout height. There is no component fade
or vertical expand/collapse. Reduced-motion settings skip animation.
Center-cover scale/crop is independent of blur. Preview extends edge pixels into
blur-only padding; export blurs the opaque RGB frame with extended boundaries.
Preview follows the display pixel density, with a 4096-pixel side safety limit;
source pixels are directly center-covered at this resolution, not downscaled to
the small foreground preview and enlarged again. Export uses full output
resolution. Live preview/export codec and GPU visual QA remains necessary.
