# Phase 2 — Local capability contracts and deterministic planning

Date: October 9, 2026. Status: **LOCAL CONTRACT/PLANNER PHASE COMPLETE — not a whole-product production release signoff.**

## Implemented

- One Rust catalog defines 37 named tools, typed arguments, generated JSON
  schemas, read/propose classification, and native adapters. There is no
  independent hand-maintained provider schema list.
- All 13 video enhancements, whole-track speed, Canvas, gain/mutes/fades,
  timeline trims/splits/moves/removals, registered asset placement/appending,
  immutable text/native shapes, element patches, and caption/transcript edits
  translate to the existing shared project operations or native compiler.
- New shared operations also support source-timed zoom corrections, patches
  to camera layout/masks on one recorded segment, and complete drawing-document
  replacement/reset in the manifest. Original files and unrelated segments
  remain unchanged. Schema 15 migrates earlier manifests in memory.
- Local schema validation runs before translation. Unknown tools/fields and
  malformed argument types fail closed. Calls are limited to 64 KiB and JSON
  depth 16; batches to 32 calls and 512 KiB. Semantic/project validation still
  owns actual clip duration, target suitability and timeline constraints.
- Compiled validators are cached. The schema validator has no HTTP/file
  reference-resolution features enabled. No tool accepts an arbitrary schema,
  filesystem path, command, URL, API key or approval token.
- Bounded project/track/clip/asset context excludes project names, track names,
  source paths, asset display names and waveforms. Pages contain at most 50
  items; serialized responses are limited to 64 KiB. Clip/transcript iteration
  avoids collecting the entire list just to return a page.
- Unsigned time values are canonical decimal strings, including nested fade
  and animation times and explicit source spans. Signed move deltas are bounded
  to the interoperable integer range. Native IDs remain stable across proposals.
- Transcript reads require native-owned, revision-bound ID/range permission.
  The model cannot grant permission. Authorized context includes segment IDs
  and linked-media ownership, without exposing out-of-range words. Linked word
  removal requires consent over every word; manual captions cannot be mistaken
  for linked media cuts. Permission changes cancel pending preparations and
  proposals. Permission setup requires the active editor with recording stopped.
- Tool preparation runs validation on a background worker and delegates to the
  native revision/fingerprint-bound preparation API. It never calls Apply.
  Shape assets use the native SVG allowlist and immutable staged output, with
  result aliases resolved by the same compiler as text/splits.
- A deterministic scripted provider exists only under `cfg(test)`. It is not
  an automatic natural-language fallback and makes no network calls.

Native entry points: `get_editor_ai_capabilities`, `read_editor_ai_context`,
`prepare_editor_ai_tools`, `set_editor_ai_transcript_consent`. They require the
trusted Windows main-window origin. Explicit user Apply remains separate and
is never in the model tool catalog.

Regenerate the inventory:

```powershell
cargo run -p kelios-ai-contract --bin capabilities --quiet
```

The output is recorded in `AI_TOOL_CAPABILITIES.md`.

## Verification completed for this increment

- `cargo test --workspace --quiet`: **288 passed**, 2 ignored entries. The
  crash-helper entry is exercised by its passing parent test; the large export
  resource test was not rerun in this increment.
- Contract crate: 11 tests, including a valid fixture and invalid type/unknown
  field/missing-required-field checks across the entire catalog; enhancement
  enum coverage; bounds and unsupported tools; exact ticks; bounded/redacted
  reads; transcript consent; oversized responses; scripted provider limits.
  All 26 direct-edit fixtures execute successfully on the shared manual/core
  path and have single-operation/grouped-operation equivalence. Compiler tests
  cover symbolic split/text/shape references and descending base-range cuts.
- Native tool adapter: 3 tests for simulation without Apply, transcript and
  batch denial, split/shape aliases, native SVG generation and unchanged base
  project on invalid candidate compilation.
- Seven new core overlay tests cover persistence/migration, rollback, invalid
  bounds/targets/overlaps, automatic suppression/reset, camera segment isolation,
  source timing through cuts/speed/reordering, and exclusion of imported media.
- Three exported-frame fixtures verify zoom after cut/speed, edited drawing
  timing/reset without sidecar modification, and camera position/mask changes
  limited to their target segment. Preview consumes the same resolved zoom plan,
  drawing document/source mapping and camera visual fields.
- Native transaction tests commit a combined overlay proposal, then grouped
  Undo/Redo restores all three values exactly and preserves original assets.
- `cargo check -p kelios --release`: passed.
- `cargo check -p kelios-ui --target wasm32-unknown-unknown`: passed.
- `cargo clippy -p kelios-ai-contract --all-targets --no-deps -- -D warnings`:
  passed. This does not claim warning-free lint for the entire existing app.

No new packaged installer or installed-desktop acceptance was run for Phase 2.
The previously accepted Phase 1 installer predates these changes. No provider
credential, actual model, cloud analysis or assistant UI was tested/enabled.

## Phase 2 completion gates

- [x] Shared zoom correction operations, source ownership, persistence/history
  and shared preview/export plan; native rendered-output fixture passed.
- [x] Shared camera layout/mask operations preserving original movement segments;
  targeted patch and exported mask/placement tests passed.
- [x] Transactional drawing-document versions, typed strokes, unchanged source
  sidecars and shared preview/export/history values; native export/reset passed.
- [x] Registry-wide argument/adapter fixtures plus native compiler/transaction
  and existing rendered-feature regression coverage. Native desktop/provider
  qualification remains a later release gate, not implied by these tests.

## Defined semantics and limits

- `set_zoom` uses the ORIGINAL recording source clock, not the current timeline.
  Updating an ID moves/resizes/changes its correction. Corrections may touch but
  cannot overlap. A correction replaces intersecting automatic blocks; scale
  1000 suppresses them. Removing an override restores automatic behavior. Cuts
  clip its phases to surviving source intervals; deleted footage receives no
  effect. Imported footage does not inherit it. Resolved zoom reads identify
  source versus timeline clocks explicitly.
- Camera patches affect one camera clip/segment, never all recorder settings.
  Circle uses the circle mask; rectangular/portrait layouts use an unmasked
  camera with explicit bounded placement. Unspecified fields are preserved.
- `set_drawing_document` is explicitly a COMPLETE replacement for one annotation
  asset, not a guessed range patch. Snapshots/strokes are typed data, not SVG or
  executable markup. Source times, view boxes, stroke IDs, point counts and
  coordinates are validated. Reset restores the original sidecar. The native
  context loader permits only registered annotation assets, scoped paths and
  bounded reads; no arbitrary file tool exists. Maximums are 64 overridden
  documents, 1024 snapshots/document and 65,536 total points/document, with
  stricter per-scene and tool payload limits. Unsupported large edits fail
  explicitly rather than truncating the original document.
- Drawing versions are inline immutable manifest/history values, not rewritten
  sidecars. The existing transaction journal atomically publishes the manifest,
  fingerprints it and retains complete versions for grouped Undo/Redo.

Explicitly unavailable: loudness/ducking analysis, transitions, automatic
transcription and primary crop/transform editing without verified manual UI
coverage. Single-clip speed remains excluded by the whole-track product
decision. These are advertised as blocked, not silently approximated.

The assistant panel still says Coming soon. OpenRouter setup is Phase 3;
proposal review/Apply UI is Phase 4. Phase 2 completes the local backend/schema
foundation, not new assistant controls, a live AI session, universal GPU parity,
or a new installed-release acceptance. Those gates must still pass before
shipping the AI feature.
