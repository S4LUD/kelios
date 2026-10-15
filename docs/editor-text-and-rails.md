# Editor rails and text styling

One left tool rail remains visible independently of drawer contents. AI and Creator
entry points live at its bottom; no right rail is rendered. Tools and AI use the
same left drawer area, with only one open at a time. Opening a drawer reserves
width on the entire workspace, including the timeline.
The drawer docks at x=64 immediately beside the rail, from the window top to
bottom, without card corners, shadow, or outer padding. The titlebar drag region
starts after the open drawer so it cannot intercept the collapse button. Tool
headers have one collapse control, not a second Back button.

Text is a separate editor, not an alias of Elements. It offers text creation
when no text clip is selected and reuses the persisted text controls for the
selected clip. A newly created text clip becomes selected. Elements contains
shapes, stickers and image imports, with shape text still available in its
existing clip settings. Sidebar and floating text fields have distinct IDs.

Element transform controls and preview gestures share one window-owned live
visual draft. Slider input paints immediately; pointer movement updates slider
values. Commits use a patch against persisted values, not the already-previewed
draft (which would accidentally produce an empty patch). Pending queue writes
do not disable or dim transform controls. Drafts remain until the durable queue
drains, then resolve to the saved value or roll back on an error. Project changes
discard stale drafts; read-only AI comparisons do not inherit live edits.
Closed drawers retain their component state but remain inert and hidden from
assistive technology. Selecting the active rail button closes its drawer.

The existing local `create_editor_element` command accepts an optional
`textStyle` object (snake_case fields inside the object). Its response, native
mutation lock, revision handling and Undo/Redo behavior are unchanged. This is
local Tauri IPC, not an HTTP API; no external Postman workspace is required.

Fields: `font_size` 8–160; `weight` 400/500/600/700/800; `italic` boolean;
`alignment` left/center/right; `vertical_alignment` top/middle/bottom;
`line_height_percent` 80–240; `letter_spacing` -5–30; `color_rgb` 0–16777215;
`effect` none/outline/shadow. Invalid values fail before writing an asset.
Text supports up to 80 characters and four lines. Text is XML-escaped, the font
must be installed, and no arbitrary SVG markup or file path is accepted.

Defaults preserve the previous bold white, centered, outlined appearance.
Old manifests omit `text_style` and deserialize with those defaults. Controls
are drafts until Apply text settings; opacity/placement retain the existing
live visual controls. Size is a maximum vector font size, automatically fitted
to the fixed element canvas. Long lines may render smaller.

The generated SVG is outlined into portable glyph paths by the existing asset
pipeline; preview and export consume that same asset. These controls do not
implement text-behind-subject segmentation, arbitrary blend modes, or a glow
filter. Outline and shadow are vector effects, not AI features.
