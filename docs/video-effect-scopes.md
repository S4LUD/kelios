# Scoped adjustments and transitions

Filters, Transitions and Enhance have separate left-menu entries. Filters offers
Original, Warm, Cool, Vivid, Soft and Black & White as thumbnail cards. Enhance
groups manual sliders into White Balance, Tone and Creative. Transitions offers
visual style cards for 18 effects at one cut or all cuts. See
`filter-transition-reference-catalog.md` for the complete names and definitions.

## Filters

`VideoFilterScope` is either `clip` (track ID and clip ID) or `track` (track ID).
Target resolution accepts video/still-image assets on Screen/Media tracks,
not audio, captions, camera or text elements. Writable/rendered adjustments
currently target the main Screen track only; Media-overlay assignments are
rejected rather than accepted without rendering. A clip must still belong to
the named track. Empty or unsupported targets are rejected, never retargeted.

The resolved owner is the original scope. Track scope is not expanded into
independent stored clip settings: future clips must inherit the track filter.
The resolved clip IDs are only the current affected-set snapshot. The shared
`video_filter_passes` ordering is clip first, then track. WebGL uses two separate
passes; export uses separate named LUTs and spatial passes in the same order.
Enhance has independent reset controls per scope. Live drafts are clip-owned,
and slider instances are keyed by scope so changing selection cancels old gestures.
Clip settings survive split, duplication and range deletion; deleting a clip
retires its settings. Track adjustments also affect subsequently added clips.

Filter processing uses an offscreen WebGL canvas and publishes complete frames
to a separate visible presentation canvas. LUT changes and transition-helper
draws cannot clear, resize or overwrite the visible image. Filter configuration
changes attempt a synchronous publish; pending seeks retain the last completed
filtered frame. The source is masked only after a filtered frame is available,
not merely because a filter was requested. Media visual properties are copied
individually without resetting the presentation's display state or inheriting
source opacity transitions. Native preview is disabled for filtered projects,
and both requested/presented markers guard against late native responses.

`set_scoped_video_adjustments` replaces the complete numeric settings for an
explicit scope in one validated history transaction. Invalid settings or a stale
target fail atomically. Original sets that scope to neutral, not the other scope.
Presets replace manual adjustments at their target; Enhance can then fine-tune.
Source thumbnail samples use the same quantized trilinear LUT, without applying
the other scope's settings. Unavailable thumbnails show an explicit placeholder.

Schema 20 adds `clip_video_adjustments` with a neutral serde default. Schemas
2–19 migrate in memory, without modifying original recordings. Older applications
reject schema 20 instead of silently exporting without clip filters.
Schema 21 adds the expanded transition catalog; schemas 2–20 migrate in memory.
Legacy effect keys remain stable, with updated display names.

## Transitions

`TransitionEditScope` is either `cut` (track ID, from-clip ID and to-clip ID)
or `all_cuts` (track ID). Only the main Screen track currently has an export
transition compositor. The named clips must form a real adjacent video cut;
reordered, deleted, gapped and non-video boundaries cannot be substituted.

`set_transitions` is a project-model edit containing that scope and either a
transition or null. Existing `set_transition` remains accepted and validated.
All cuts are resolved before mutation. Each duration is bounded independently
to half the shorter neighboring clip, aligned to project frames, and at least
50ms/one frame. Zero-duration requests fail. Too-short cuts are excluded from
all-cuts application; a specific too-short cut fails. Removing transitions may
target short cuts. A failed scoped edit changes nothing. A scoped
edit is one normal native history transaction, using existing session/revision,
save, recovery and Undo/Redo machinery—not a sequence of UI requests.

Cut markers open the dedicated Transitions panel; None removes an effect. The panel
supports one cut/all cuts, duration, a Preview Cut action and mixed-setting notice.
Native manual/proposal transactions retain revision, ownership and validation
checks and publish one history step for all-cuts edits.

The live compositor uses the export engine's centered, integral-frame overlap,
holding outgoing/incoming endpoints inside their retained trims. It draws each
clip's filtered/cropped/scaled/positioned source before blending, then applies
the live Smart Zoom transform. Camera, text, captions, pointers and branding stay
above it. Audio stays on the existing timeline clock. Projects with transitions
use the HTML video path to avoid a native video surface covering the compositor.
Only two nearby source decoders are warmed; transient buffers show a loading
status, decoder failures report an error, hidden workspaces pause helper decoders,
and unmount/config changes release them. Compositing buffers are capped at 1080p.

Spatial transitions use a shared WebGL2 compositor; Blur uses a reusable Canvas2D
Gaussian compositor. Gallery thumbnails use the same renderers, one GPU context
for the entire gallery, rather than CSS
approximations or a context per preset. Hover/keyboard-focus samples pause for
hidden documents and respect reduced-motion preferences. Contexts, textures,
programs, shaders, event listeners and observers are retired on unmount.
Native export uses custom RGB `xfade` expressions matching the preview formulas,
with explicit pure-source endpoints and clamped sampling. Blur adds a dense,
frame-timed two-axis Gaussian after its eased dissolve. Saved Gauss transitions
resolve to Blur; Gauss is absent from the picker. Move differs from Swipe.
Unsupported graphics devices report a preview
error rather than silently substituting another transition. Export does not
require the preview's GPU context.

## Verification

Project tests exercise scope serialization, explicit ownership, clip-before-track
ordering, invalid/stale boundaries, frame/timebase duration bounds, atomic
all-cuts edits, persistence and no timing/asset mutation. Native tests exercise
proposal compilation and history snapshots. FFmpeg tests decode scoped filter
ordering and all three transition outputs with retained audio/timing. Offline
runtime tests cover transition geometry, trim holds, buffering and cleanup,
and two-pass GPU state/ownership. The optional `test-smooth-blur-render.mjs`
checks actual Edge blur pixels, endpoints, edge padding, and 6px timeline clip
gaps in both densities. The native blur audit decodes a real exported video and
checks diffusion on both axes, sharp unaffected frames, symmetry, and duration.
Real desktop GPU/WebView presentation remains
manual QA; automated mocks do not establish pixel-perfect hardware rendering.
