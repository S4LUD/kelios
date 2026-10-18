# Canvas Fit and Fill

Choose a Canvas aspect (for example 9:16), then select Fit or Fill under Video
framing. Fit remains the default and shows the full video. Fill scales the video
proportionally to cover the available canvas and clips the excess. Landscape
footage in a portrait canvas shows its center rather than stretching it.

Horizontal/vertical position selects the visible part of the cropped source:
0% keeps the left/top edge, 50% centers, and 100% keeps the right/bottom edge.
Center video resets both positions. Position on an axis without excess footage
has no visual effect. Fit centers the full video and retains saved Fill positions
for switching back. Padding remains outside a separate clipping viewport; Color,
Glass Video, and Image Pattern continue to fill those surrounding areas.

In 9:16 + Fill with 0% padding, the video covers the entire canvas, so the
Background heading, mode chooser and background-specific controls are hidden.
Padding stays available on the current page; increasing it above 0% immediately
restores the controls. This uses the live padding draft without replacing the
active slider. Other ratios and Fit retain their normal background controls.
Visibility never resets the chosen background, color, glass settings or image.

Framing applies to the composed source video, including its source-space camera,
captions, annotations, transitions and imported visual overlays. Those elements
can be cropped too; they are not independently stretched or repositioned. The
export watermark and preview fullscreen button remain attached to the output
canvas, outside the cropped source viewport.

## Persistence and timing

Schema 25 adds `output_canvas.framing` with `fit`, `x_percent`, and `y_percent`.
Older manifests default to centered Fit, preserving their existing appearance.
`SetCanvasFraming` validates positions 0–100 and is undoable/saveable with the
normal project edit transaction. It does not change source trims, clip starts,
speeds, transition durations, audio, or overall project duration. It changes
placement only, not the output dimensions selected by aspect/resolution/padding.

Preview uses the shared project placement math and an overflow-hidden padded
viewport. Slider drafts update layout directly, without media seeks, playback
pauses, or additional animation clocks. The native video aperture is disabled
for Fill, including late native responses, to prevent an unclipped frame leaking
outside the portrait canvas. Filters and transition compositors stay inside the
same source-space content layer. Export scales/crops that composed source before
placing it over the selected background. Codec even-pixel rounding may differ
from subpixel preview geometry by a pixel at an edge.

## Verification

Pure geometry/edit tests cover aspect preservation, normalized portrait sources,
center/edge positioning, padding, legacy decoding, validation, and timing/source
isolation. Synthetic FFmpeg exports verify center/left/right/top/bottom crop
pixels, Fit bars, all three backgrounds with padding, output duration, and
byte-identical decoded audio between Fit and Fill. UI and offline wiring checks
cover controls, clipping, native guard, and watermark/fullscreen ownership.
These tests do not launch the desktop app or use real projects. Desktop visual
and playback smoothness QA remains manual.
