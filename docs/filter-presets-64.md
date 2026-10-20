# Imported creative filter catalog

`assets/filter-presets-64.json` preserves the supplied `filter_presets_64.json`
catalog: all 64 IDs, names, categories, descriptions, best-for labels, control
definitions, and adjustment values. It is bundled at build time, not read from
the user's Downloads directory or fetched from a service at runtime.

The Filters panel retains Original, Warm, Cool, Vivid, Soft, and Black & White
under Essentials. The 64 additional presets appear in their eight supplied
categories. The gallery starts directly with presets, without scope instructions
or a search field.
Categories are displayed as labeled sections, not a category dropdown. The side
panel always targets the whole main video track. Right-click a main video clip
and choose Filters to open a persistent, non-modal gallery for only that clip.
It stays bound to the clicked clip when selection changes and shares the
Enhance inspector's animation, explicit close, and project-ownership checks.
Original stays available in Essentials so users can reset
the current target. Presets replace all adjustments on that fixed track or clip;
the existing edit queue, undo/redo, project persistence, and export paths apply.

Exposure values in the source file are EV. Kelios stores exposure in 1/50-EV
units, so conversion is `round(EV * 50)`. The maximum rounding difference is
0.01 EV. Other controls are imported exactly, without clamping or substitutions.
The original EV values remain unchanged in the bundled JSON.

Catalog validation rejects missing/unknown controls, unsupported units/schema,
duplicate IDs, fractional integer sliders, out-of-range values, or missing
metadata. The immutable validated catalog is parsed once per application process.

Sample cards apply the same LUT and sharpness/grain/vignette processing as
timeline thumbnails. Both galleries use two cards per row. Each gallery has one
script subscription, with one renderer queue and IntersectionObserver shared
across sidebar and floating galleries in the WebView. Only small preset
descriptors and card IDs are sent at mount; no LUTs are generated during the
initial panel render. Each card reserves its thumbnail space with a skeleton.
Only visible loading cards shimmer; reduced-motion users get static skeletons.
Each preview replaces its own skeleton as it completes; labels and selection
remain usable without waiting for other previews.

Offscreen cards defer decoding and processing (80px visibility buffer). A source
is decoded/resized once per URL and raster size, then reused across presets.
Completed RGBA samples use a source/dimensions/settings key, so scrolling
and reopening reuse pixels. Both stores are least-recently-used
and byte bounded: 4 MiB for sources, 16 MiB for completed samples. They last for
the WebView lifetime, never write media files, and do not change project effects.
Prepared Rust LUTs are cached separately by adjustment settings (128 entries,
typed byte arrays), allowing a different source to reuse the same color tables.

The existing local document-eval bridge now prepares a color table on demand:

- Rust sends `catalog` entries with `id`, `preset_id`, `enabled`, and `cache_key`,
  followed by the existing `{source,cards}` subscription. No LUT is included.
- After a visible uncached card has source pixels, JavaScript sends
  `{prepare:token,preset_id}`. The opaque token is unique within that evaluator.
- Rust yields two animation frames, looks up the immutable validated preset,
  and replies `{prepared:token,config}` using the same `adjustment_config` math
  as preview/export. Unknown preset IDs return `config:null`.
- JavaScript matches the token, caches successful configs, and rechecks owner,
  source and visibility before painting. Null or timed-out (15s) replies settle
  that card as unavailable rather than leaving a permanent skeleton. Stopping
  or replacing a catalog cancels pending requests; stale tokens are ignored.

This is an in-WebView channel, not a new network or native IPC endpoint. Original
needs no LUT, and completed pixel-cache hits need no preparation request.

Pixel work yields between batches targeting 4ms, checking elapsed time every two
rows. This is a scheduling budget, not a hard timing guarantee or FPS cap.
Full-image coordinates and neighbor reads preserve sharpness, grain, and
vignette without slice seams. Hidden, replaced, or detached cards cannot publish
stale results. Unneeded pending image loads are cancelled; loads time out after
15s. Failed sources share a 5s retry cooldown instead of decoding once per card.
Closing one gallery does not cancel the other gallery's work.

`node scripts/test-filter-samples.mjs` includes a synthetic 70-card/12-visible
192×108 benchmark comparing uninterrupted CPU processing, queued slices, and a
warm reopen. Its timings are diagnostic, not pass/fail thresholds or desktop
opening/scrolling measurements. Real WebView layout/frame timing remains manual.
The service exposes local counters through
`globalThis.__keliosFilterSamples.diagnostics()`; no telemetry is sent.
Grid virtualization is deliberately deferred until desktop measurements show
card DOM/layout is a bottleneck; headings, keyboard navigation, and scroll
geometry remain unchanged.

Automated checks cover every preset and property, exposure conversion, invalid
data rejection, category/reset behavior, lazy sample loading, creative
pixel parity, concurrent panels, cache eviction/budgets, cached reopen, failed
loads/timeouts, demand-driven color preparation, independent skeleton readiness,
prepared-table reuse, mid-render cancellation, stale-result rejection, and teardown.
Pass the generated public directory to `test-filter-samples.mjs` to verify the
actual WASM and packaged skeleton CSS as well as source/runtime tests.
Desktop visual review of the expanded gallery remains manual.
