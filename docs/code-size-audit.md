# 500-line refactoring audit

Audit date: 2026-10-16 (Asia/Manila). Code baseline: `e19d3f5`.
Scope corrected per the user's clarification: **only production project code
requires refactoring. Testing code is excluded.**

The audit itself changed no implementation. User-authorized refactoring progress
is recorded below; untouched inventory entries retain their original audit counts.

## Scope

- Application, library, native service, production script and UI stylesheet code.
- The threshold is **500 or more production lines per file**.
- Dedicated test files, test scripts, inline test modules and test-only helpers
  are excluded. Tests do not need to be split or moved to satisfy this rule.
- Dependencies, generated/build output, managed skills, documentation, lockfiles
  and configuration/data files remain excluded.
- Physical file lengths below are reference information only. For mixed files,
  the refactoring decision uses the non-test production portion, not total length.

## Corrected findings

- **Progress: 38 of 38 inventoried production files refactored across 37 completed batches.**
- **0 inventoried production files remain pending.** All three inventoried UI stylesheets are complete.
- **0 remaining inventory entries contain more than 1,000 production lines.**
- The earlier figure of 50 included dedicated tests and files whose excess
  length came from inline tests. It is not the production-refactoring backlog.
- Existing build and regression checks do not enforce this source-size rule.
- The latest implementation commit touched eight files still above the
  production-code threshold. Adding small feature modules did not resolve
  those oversized callers.

## Complete production-refactoring inventory

✅ Done + strikethrough means the production refactor is complete; ⬜ Pending
means work remains. Completed rows show original → current line counts and stay
in this table for tracking. Desktop visual QA is separate and remains outstanding
for the completed UI batches; detailed verification is recorded below.

| Status | Production lines | Physical file lines | File |
| --- | ---: | ---: | --- |
| ✅ Done | 1,665 → 415 | 1,665 → 415 | ~~`crates/kelios-project/src/edits.rs`~~ |
| ✅ Done | 1,537 → 3 | 1,537 → 3 | ~~`assets/editor.css`~~ |
| ✅ Done | 1,397 → 479 | 1,485 → 567 | ~~`src/app/features/editor/editor_preview.rs`~~ |
| ✅ Done | 1,175 → 109 | 1,179 → 113 | ~~`crates/kelios-project/src/lib.rs`~~ |
| ✅ Done | 1,173 → 310 | 1,252 → 389 | ~~`src/app/features/editor/editor_playback.rs`~~ |
| ✅ Done | 1,160 → 369 | 1,175 → 386 | ~~`src/app/features/editor/editor_tools_panel.rs`~~ |
| ✅ Done | 1,023 → 433 | 1,369 → 779 | ~~`crates/kelios-encode/src/editor_export_graph.rs`~~ |
| ✅ Done | 977 → 491 | 977 → 491 | ~~`src-tauri/src/app/commands/editor_proposals.rs`~~ |
| ✅ Done | 942 → 379 | 1,221 → 658 | ~~`src-tauri/src/app/commands/ai_editor.rs`~~ |
| ✅ Done | 827 → 421 | 892 → 486 | ~~`src/app/features/editor/editor_ai_chat.rs`~~ |
| ✅ Done | 780 → 93 | 842 → 155 | ~~`src/app/features/editor/editor_commands.rs`~~ |
| ✅ Done | 756 → 444 | 775 → 463 | ~~`src/app/features/editor/editor_timeline.rs`~~ |
| ✅ Done | 755 → 308 | 1,259 → 818 | ~~`crates/kelios-cam/src/background.rs`~~ |
| ✅ Done | 733 → 87 | 733 → 87 | ~~`src/app/state/models.rs`~~ |
| ✅ Done | 731 → 355 | 731 → 355 | ~~`src-tauri/src/app/commands/editor_transaction_store.rs`~~ |
| ✅ Done | 730 → 236 | 739 → 245 | ~~`src/app/features/editor/editor_timeline_tracks.rs`~~ |
| ✅ Done | 716 → 33 | 732 → 49 | ~~`crates/kelios-ai-contract/src/lib.rs`~~ |
| ✅ Done | 693 → 373 | 718 → 398 | ~~`src-tauri/src/app/commands/editor_mutation.rs`~~ |
| ✅ Done | 684 → 461 | 1,110 → 891 | ~~`src-tauri/src/app/ai/provider.rs`~~ |
| ✅ Done | 667 → 425 | 667 → 427 | ~~`src-tauri/src/app/commands/editor_batch_export.rs`~~ |
| ✅ Done | 640 → 434 | 1,063 → 858 | ~~`src-tauri/src/app/speech/mod.rs`~~ |
| ✅ Done | 637 → 235 | 647 → 245 | ~~`crates/kelios-engine/src/control.rs`~~ |
| ✅ Done | 634 → 411 | 781 → 558 | ~~`src-tauri/src/app/commands/editor_import.rs`~~ |
| ✅ Done | 614 → 454 | 686 → 526 | ~~`crates/kelios-engine/src/recording_loop.rs`~~ |
| ✅ Done | 607 → 454 | 607 → 454 | ~~`src-tauri/src/app/windows/controls.rs`~~ |
| ✅ Done | 604 → 409 | 661 → 468 | ~~`src-tauri/src/app/commands/editor_loading.rs`~~ |
| ✅ Done | 603 → 337 | 963 → 697 | ~~`crates/kelios-project/src/auto_zoom.rs`~~ |
| ✅ Done | 602 → 461 | 771 → 632 | ~~`src-tauri/src/app/licensing/mod.rs`~~ |
| ✅ Done | 596 → 3 | 596 → 3 | ~~`assets/overlays.css`~~ |
| ✅ Done | 590 → 3 | 590 → 3 | ~~`assets/recorder.css`~~ |
| ✅ Done | 590 → 481 | 666 → 557 | ~~`src-tauri/src/app/commands/recording.rs`~~ |
| ✅ Done | 552 → 479 | 552 → 479 | ~~`crates/kelios-engine/src/session.rs`~~ |
| ✅ Done | 527 → 320 | 563 → 356 | ~~`src/app/features/annotations/annotation_overlay.rs`~~ |
| ✅ Done | 524 → 354 | 524 → 354 | ~~`src-tauri/src/app/core/state.rs`~~ |
| ✅ Done | 524 → 308 | 600 → 384 | ~~`src/app/features/editor/timeline_selection.rs`~~ |
| ✅ Done | 514 → 367 | 574 → 427 | ~~`src-tauri/src/app/commands/editor_narration.rs`~~ |
| ✅ Done | 509 → 349 | 560 → 400 | ~~`src/app/screens/area_selection.rs`~~ |
| ✅ Done | 505 → 414 | 583 → 492 | ~~`src-tauri/src/app/commands/editor_ai_analysis.rs`~~ |

## Removed from the refactoring backlog

### ✅ Completed batch 1: editor side panels

`editor_tools_panel.rs` was reduced from 1,175 to 386 physical lines (369
production lines). Responsibilities were extracted into actual child modules:

| Physical lines | New module under `src/app/features/editor/editor_tools/` |
| ---: | --- |
| 74 | `rail.rs` |
| 141 | `text_panel.rs` |
| 107 | `elements_panel.rs` |
| 276 | `element_controls.rs` |
| 155 | `asset_library.rs` |
| 61 | `audio_controls.rs` |
| 133 | `captions_panel.rs` |

Existing public entry points are preserved through re-exports. The dispatcher
and existing Rust test block are unchanged. Source-wiring regressions follow the
new module paths; their assertions remain in place. Verification: wasm frontend
check, 109 UI tests and all 33 offline checks passed. Desktop visual verification
was not performed. This batch is uncommitted.

### ✅ Completed batch 2: editor preview

`editor_preview.rs` was reduced from 1,485 physical / 1,397 production
lines to 567 physical / 479 production lines. Its existing 88-line Rust test
block remains unchanged and in place; it is excluded from the production limit.
The entry point retains preview composition and state ownership, with focused
child modules under `src/app/features/editor/preview/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 309 | `element_drag.rs` | Gesture lifecycle and live overlay styling |
| 332 | `playback_clock.rs` | Native preview lifecycle, playback clock and frame geometry |
| 110 | `seek_sync.rs` | Source seeking and recording-overlay synchronization |
| 166 | `video_presentation.rs` | Current/next video slots and visual presentation |
| 157 | `secondary_media.rs` | Camera, annotation and independent audio descriptors |
| 255 | `overlays.rs` | Typed overlay descriptors and editing interactions |
| 103 | `fullscreen.rs` | Fullscreen transport and focus |

Custom hooks execute unconditionally in the original preview owner's scope.
Overlay rendering borrows the project rather than cloning it for another
component. Replay gates, audio routing, element commits, filters, transitions,
canvas layers and branding retain their existing wiring.

Verification: wasm frontend check, 109 UI tests and all 33 offline checks passed.
Canonical-source comparisons confirmed unchanged gesture/style and playback
scheduling implementations; the original Rust test block was checked verbatim.
Source-wiring checks now follow extracted modules, with whitespace-tolerant
matching where formatting changed. Desktop decoder/visual QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 3: editor playback

`editor_playback.rs` was reduced from 1,252 physical / 1,173 production
lines to 389 physical / 310 production lines. Its three existing Rust test
modules (79 lines total) remain unchanged and in place.

The entry point retains transport orchestration, shared media lookups, clock
readouts and compatibility re-exports. Focused child modules under
`src/app/features/editor/playback/` own the extracted responsibilities:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 230 | `layout.rs` | Layout transitions, fitted canvas and overlay geometry |
| 252 | `recording_overlays.rs` | Auto-zoom, cursor/ripples and captions |
| 192 | `replay.rs` | Freeze-frame retention, replay readiness and cancellation |
| 125 | `audio_sync.rs` | Master audio selection, source mapping, gain/fades and seeking |
| 245 | `video_sync.rs` | Buffered visual handoffs, camera/overlay sync and media seeking |

Existing call paths and playback scope ownership are preserved. Canonical-source
comparisons verified that all five extracted implementations match the originals,
apart from required visibility and relative asset-path changes. All three
original Rust test blocks were checked verbatim. Source-wiring checks follow
the module tree and tolerate formatting whitespace without dropping assertions.

Verification: wasm frontend check, 109 UI tests and all 33 offline checks passed.
Desktop decoder/visual QA remains outstanding. This batch is uncommitted.

### ✅ Completed batch 4: timeline composition and track interactions

Two production targets are now below the limit:

| File | Previous production / physical lines | Current production / physical lines |
| --- | ---: | ---: |
| `editor_timeline.rs` | 756 / 775 | 444 / 463 |
| `editor_timeline_tracks.rs` | 730 / 739 | 236 / 245 |

Their existing density and context-menu Rust test blocks remain unchanged and
in place. Timeline state, effect ownership and public component entry points
remain in the original modules. Rendering helpers borrow the existing project
and share copied signal handles instead of introducing new state owners.

| Production / physical lines | New module under `src/app/features/editor/` | Responsibility |
| ---: | --- | --- |
| 367 | `timeline/toolbar.rs` | Transport, history, speed, zoom, density and layout controls |
| 158 | `timeline/ruler.rs` | Ruler presentation, scrubbing and timing guides |
| 77 | `timeline/layout.rs` | Density preference and expanded-workspace focus handling |
| 55 | `timeline/speed_picker.rs` | Shared discrete speed picker |
| 410 | `timeline_tracks/clip_view.rs` | Clip presentation, selection and pointer capture |
| 310 | `timeline_tracks/clip_drag.rs` | Drag/trim calculations, snapping and lane validation |
| 118 | `timeline_tracks/clip_menu.rs` | Session-guarded clip actions and keyboard menu behavior |

Existing source-wiring assertions follow the module tree; only module paths and
format-sensitive matching changed. Canonical comparisons verified all seven
extracted module bodies against the original extraction, and both existing
Rust test blocks were checked verbatim.

Verification: wasm frontend check, 109 UI tests, all 33 offline checks and the
recorded-audio track wiring check passed. Desktop drag/trim, scrubbing and menu
visual QA remain outstanding. This batch is uncommitted.

### ✅ Completed batch 5: editor command coordination

`editor_commands.rs` was reduced from 842 physical / 780 production lines
to 155 physical / 93 production lines. The existing rename test helper and
speed/playhead test module (62 lines total) remain unchanged and in place.
Public call paths are preserved through re-exports.

| Production / physical lines | New module under `src/app/features/editor/commands/` | Responsibility |
| ---: | --- | --- |
| 287 | `mutation_queue.rs` | Serialized edits, transaction guard and durable drag completion |
| 235 | `playback_edits.rs` | Playhead remapping, speed edits and track mute handling |
| 189 | `media_imports.rs` | Recording open/delete, transcript/media import and element creation |
| 130 | `history.rs` | History refresh, undo/redo and multi-step restoration |

The queue retains its original owner, sequencing and revision/session checks.
Native command names, arguments, cancellation handling and response processing
are unchanged. Canonical comparisons verified all four extracted module bodies;
the original Rust test-only blocks were checked verbatim.

Verification: warning-free wasm frontend check, 109 UI tests and all 33 offline
checks passed. Live native picker, persistence and undo/redo interaction QA was
not performed. This batch is uncommitted.

### ✅ Completed batch 6: AI chat request lifecycle

`editor_ai_chat.rs` was reduced from 892 physical / 827 production lines
to 486 physical / 421 production lines. The existing compact-display helper
and Rust test module (65 lines total) remain unchanged and in place.

| Production / physical lines | New module under `src/app/features/editor/ai_chat/` | Responsibility |
| ---: | --- | --- |
| 258 | `models.rs` | Existing response models, review summaries and source-time mapping |
| 39 | `state.rs` | Copied signal handles shared by lifecycle hooks |
| 258 | `submission.rs` | Submission, bounded history, retry and proposal review retrieval |
| 179 | `lifecycle.rs` | Connection/project invalidation and stream subscription cleanup |

Signals remain owned by the original chat component. Custom hooks execute
unconditionally in that same scope; request epochs, revision checks, response
ordering, approval controls and edit-queue release before networking are
preserved. No native command names or payload contracts changed.

Canonical comparisons verified all four extracted module bodies after removal
of unnecessary mutable bindings; the original Rust test-only blocks were
checked verbatim. Source-wiring checks follow the new paths and tolerate
formatting whitespace without dropping their behavioral assertions.

Verification: warning-free wasm frontend check, 109 UI tests and all 33 offline
checks passed. No provider requests, media uploads or live chat/persistence
interactions were performed. Desktop interaction QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 7: timeline selection gestures

`timeline_selection.rs` was reduced from 600 physical / 524 production
lines to 384 physical / 308 production lines. Its existing 76-line Rust test
module remains unchanged and in place.

The 237-line `selection/gestures.rs` child module owns gesture arming,
move/resize calculations and group magnetic snapping. Selection state,
pending-save feedback, revision/session validation, persistence and cancellation
remain in the original module. Public gesture call paths are preserved through
re-exports, without adding a new signal owner.

Canonical comparison verified the extracted gesture implementation; the existing
Rust test block was checked verbatim. Source-wiring assertions follow the module
tree and tolerate formatting whitespace without dropping checks.

Verification: warning-free wasm frontend check, 109 UI tests and all 33 offline
checks passed. Desktop group drag/resize and persistence interaction QA remain
outstanding. This batch is uncommitted.

### ✅ Completed batch 8: annotation overlay geometry

`annotation_overlay.rs` was reduced from 563 physical / 527 production
lines to 356 physical / 320 production lines. Its existing 36-line Rust test
module remains unchanged and in place.

| Production / physical lines | New module under `src/app/features/annotations/overlay/` | Responsibility |
| ---: | --- | --- |
| 74 | `input_geometry.rs` | Tool-toggle rules, pointer normalization, toolbar bounds and stroke widths |
| 167 | `stroke_geometry.rs` | Eraser hit testing, distances, colors and SVG stroke paths |

The original component retains drawing state, pointer capture, status polling,
scene publishing and undo/redo history. Shared color/path helper entry points
are preserved through re-exports. Canonical comparisons verified both extracted
implementations; the existing Rust test block was checked verbatim.

Verification: warning-free wasm frontend check, 109 UI tests and all 33 offline
checks passed. No screen capture or native scene changes were triggered.
Desktop drawing/erasing interaction QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 9: capture-area geometry

`area_selection.rs` was reduced from 560 physical / 509 production lines
to 400 physical / 349 production lines. Its existing 51-line Rust test
module remains unchanged and in place.

The 169-line `screens/area_selection/geometry.rs` module owns selection rectangles,
resize corners, bounded movement/resizing, display-coordinate mapping and action
placement. The original component retains polling, pointer capture, rendering,
locked-state behavior and native completion.

Canonical comparison verified the extracted geometry; the existing Rust test
block was checked verbatim. Verification: warning-free wasm frontend check,
109 UI tests and all 33 offline checks passed. No capture or native area-picker
completion was triggered. Desktop interaction QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 10: UI state model domains

`state/models.rs` was reduced from 733 to 87 production/physical lines,
retaining common responses and the original type paths through re-exports.
Domain definitions now live under `src/app/state/models/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 233 | `recording.rs` | Recording status, device settings, camera appearance and start/countdown payloads |
| 83 | `preferences.rs` | Application preferences and unchanged defaults |
| 105 | `overlay_documents.rs` | Annotation, teleprompter and notes payloads |
| 66 | `capture_area.rs` | Capture-area requests, selections and completion payloads |
| 144 | `editor.rs` | Editor sessions, revisions, edits, history, exports and recording library |
| 91 | `timeline.rs` | Preview descriptors and clip-drag state |

All 72 original model names and all serde attributes were checked against the
original source. Canonical comparisons verified every extracted definition,
default and method. Field types, wire names and defaults are unchanged.
Moved declarations retain their original application-only visibility using
`pub(in crate::app)`; no external contract or command behavior was changed.

Verification: warning-free wasm frontend check, 109 UI tests and all 33 offline
checks passed. The existing dark-theme source guard follows the model modules.
No live native commands or external services were exercised. This batch is
uncommitted.

### ✅ Completed batch 11: transactional project edits

`kelios-project/src/edits.rs` was reduced from 1,665 to 415 production/physical
lines. The entry point retains the transactional candidate boundary, exhaustive
operation dispatcher, effect normalization and original error definitions.
Domain implementations now live under `crates/kelios-project/src/edits/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 254 | `assets.rs` | Asset placement and independent element/audio lane validation |
| 150 | `audio.rs` | Audio trimming, duplication, movement, gain, fades and mute |
| 188 | `captions.rs` | Caption creation, removal, timing and presentation |
| 193 | `clip_timing.rs` | Clip trimming, movement, duplication, deletion, splitting and packing |
| 119 | `helpers.rs` | Clip lookup, unique IDs and checked timing arithmetic |
| 146 | `ranges.rs` | Timeline-range deletion |
| 160 | `sidecars.rs` | Recording-linked timing and sidecar synchronization |
| 154 | `speed.rs` | Track/clip retiming and linked media/transcript timing |
| 236 | `transcripts.rs` | Transcript text, linked words and word-range deletion |
| 159 | `visual.rs` | Crop, framing, element appearance, camera layout and drawing overrides |

All 50 original edit operations are routed exactly once. Domain dispatch consumes
the original operation without an extra clone. The original mutation bodies,
transaction methods, effect normalization, error variants and messages were
verified by canonical-source comparisons. Validation and publication remain
inside the original all-or-nothing edit boundary. Existing tests were not moved
or modified.

Verification: all 150 project tests, 109 UI tests and 33 offline checks passed.
Wasm frontend and native encoder checks passed without warnings. The recording
import wiring guard follows the extracted source modules; its existing
duplication assertion tolerates formatting whitespace. No user projects were
opened, changed or exported. This batch is uncommitted.

### ✅ Completed batch 12: project schema and domain definitions

`kelios-project/src/lib.rs` was reduced from 1,179 physical / 1,175 production
lines to 113 physical / 109 production lines. The root retains shared constants,
stable public re-exports and unchanged existing test-module declarations.
Definitions and project helpers now live under `crates/kelios-project/src/schema/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 44 | `assets.rs` | Asset metadata, kinds and waveform descriptors |
| 116 | `audio.rs` | Audio adjustment defaults and imported-video audio helpers |
| 93 | `canvas.rs` | Canvas/background settings, sizing and content bounds |
| 229 | `edit_operations.rs` | Unchanged serialized edit operations and selection transforms |
| 64 | `elements.rs` | Element designs, text styling and validation |
| 114 | `manifest.rs` | Manifest fields, constructor and duration |
| 245 | `recording.rs` | Recording initialization, source-clock mapping and camera settings |
| 146 | `timeline.rs` | Timebase, frame rate, tracks and source/timeline clip mapping |
| 51 | `transcripts.rs` | Transcript records, text and caption styling |
| 117 | `transitions.rs` | Transition records and the existing 18-effect catalog |
| 145 | `visual.rs` | Visual adjustments, element patches and camera composition defaults |

All 39 original root public definitions and all serde attributes were checked
against the original source. Canonical comparisons verified every extracted
definition, default and method. Public import paths, operation tags, field types,
schema version and saved-project defaults remain unchanged. Existing tests and
their module declarations were not refactored.

Verification: 150 project tests, 109 UI tests and all 33 offline checks passed.
Wasm frontend and native encoder checks passed without warnings. The transition
catalog and recorded-audio source guards follow the new schema modules, with
whitespace-tolerant catalog matching. No user projects were opened or modified.
This batch is uncommitted.

### ✅ Completed batch 13: export graph stages

`editor_export_graph.rs` was reduced from 1,369 physical / 1,023 production
lines to 779 physical / 433 production lines. Its existing 346-line Rust test
block remains unchanged and in place; it is excluded from the production limit.

The entry point retains input allocation, primary screen/camera/annotation/canvas
composition and final graph assembly. Focused stages now live under
`crates/kelios-encode/src/export_graph/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 83 | `audio.rs` | Shared audio source mapping, tempo, gain, fades, delay and mixing |
| 139 | `media_overlays.rs` | Imported media and element composition/animation |
| 248 | `motion.rs` | Auto-zoom scale, focus, framing and easing expressions |
| 250 | `pointer.rs` | Cursor/ripple overlays, bounded event chunks and recording-range visibility |
| 54 | `transitions.rs` | Frame-aligned transition overlap and screen joining |

Canonical comparisons verified all five extracted stages. The main graph
orchestration was compared against the original after replacing only the
extracted media stage with its call, preserving filter order, labels, input
sharing, timing and audio behavior. Original Rust tests were checked verbatim;
the public shared-audio entry point remains available through a re-export.

Verification: encoder check passed without warnings; 76 encoder library tests
passed with 3 ignored, 109 UI tests passed, and all 33 offline checks passed.
Existing graph wiring guards follow the extracted modules. The ambient guard
now checks the actual media-stage call order, and formatting-sensitive checks
accept whitespace without dropping their assertions. No user projects were
opened or exported. This batch is uncommitted.

### ✅ Completed batch 14: auto-zoom motion responsibilities

`auto_zoom.rs` was reduced from 963 physical / 603 production lines to
697 physical / 337 production lines. Its existing 360-line Rust test block
remains unchanged and in place; it is excluded from the production limit.

The entry point retains plan settings, segment definitions, generation and
timeline transforms. Focused modules now live under
`crates/kelios-project/src/auto_zoom/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 73 | `interactions.rs` | Interaction/cursor records and continuous cursor interpolation |
| 175 | `drag_activity.rs` | Drag-aware activity, stable-focus thresholds and framing points |
| 205 | `motion.rs` | Motion timing, easing and continuous focus/framing transitions |

Canonical-source comparisons verified all three extracted implementations and
the retained settings, plan generation and timeline transform implementation.
Public definitions, serde attributes, algorithm version and motion constants
are unchanged. Public import paths are preserved through re-exports.
The original Rust test block was checked verbatim.

Verification: 150 project tests, 109 UI tests, 76 encoder library tests
(3 ignored) and all 33 offline checks passed. Wasm frontend compilation passed
without warnings. The existing drawing/drag source guard follows the extracted
auto-zoom modules. No user recordings or projects were changed.
Desktop capture/preview interaction QA remains outstanding. This batch is
uncommitted.

### ✅ Completed batch 15: closed AI tool contract

`kelios-ai-contract/src/lib.rs` was reduced from 732 physical / 716 production
lines to 49 physical / 33 production lines. Its existing test-only fake provider
and test-module declaration remain unchanged and in place. The root retains
shared limits and stable public re-exports. Focused modules now live under
`crates/kelios-ai-contract/src/contract/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 53 | `scalars.rs` | Bounded scalar types and their JSON schemas |
| 196 | `arguments.rs` | Tool argument definitions and schema restrictions |
| 124 | `registry.rs` | Closed tool catalog, validation, blocked tools and inventory |
| 246 | `instructions.rs` | Validated tool-call conversion into editor intentions |
| 97 | `reads.rs` | Consent-bounded reads, response limits and redaction |

Canonical comparisons verified all five extracted implementations. Serialized
capabilities for all 38 tools matched exactly before and after the split,
including names, descriptions, access and parameter schemas. The capability JSON
SHA-256 remained `4377bb42bffc7ca68d170da6ae49ce5622cbb3eb44ff95cb6b2a1020440de203`.
Wire formats, public imports, validation limits and permissions are unchanged.
The temporary compatibility probe was removed after verification; existing tests
were not modified or moved.

Verification: 12 contract tests, 109 UI tests and all 33 offline checks passed.
Wasm frontend compilation and whitespace checks passed. API-engineering guidance
kept verification focused on the existing local contract rather than introducing
external setup or contract changes. No provider calls, live native commands or
user-project changes were made. This batch is uncommitted.

### ✅ Completed batch 16: editor stylesheet responsibilities

`assets/editor.css` was reduced from 1,537 production/physical lines to a
3-line entry-point comment. Its original rules now live in focused startup
assets under `assets/editor/`, registered explicitly in `runtime.rs`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 44 | `00-shell.css` | Window surface tokens, native video masking and main shell |
| 69 | `01-effects.css` | Filter/transition controls, adjusted-frame presentation and errors |
| 73 | `02-navigation.css` | Project navigation and export dialogs |
| 165 | `03-workspace.css` | Project library, workspace layout and drawer slots |
| 152 | `04-panels.css` | Tool panels, asset/element controls and history |
| 192 | `05-ai.css` | AI conversation, review and composer |
| 147 | `06-preview.css` | Preview canvas/media, overlays, transport and caption controls |
| 276 | `07-timeline.css` | Timeline tracks, ruler, selection and clip inspector |
| 156 | `08-drawer.css` | Drawer readability, canvas/adjustment controls and responsive overrides |
| 143 | `09-creator.css` | Creator dialogs, voice controls and shared drawer actions |
| 120 | `10-dock.css` | Docked rail/drawers, compact density and final text-setting overrides |

Every original nonblank CSS line was compared in shipped cascade order and
remains identical, including comments, declarations, selectors, media queries,
keyframes and specificity. The normalized-source SHA-256 remained
`511318f84c0f7c0140e3193860c57183353bb03e862e38522a516d8890e5fdef`.
This was not a redesign or a new repository audit.

The packager sorts static-head assets by source path, independently of component
link order. Numeric module prefixes preserve the original internal cascade both
before startup and in runtime links. All modules retain static-head registration;
there are no CSS import loading chains. A new offline wiring guard verifies the
complete, bounded module set and registration order. Its optional bundle mode
also checks generated HTML ordering and that packaged stylesheet links resolve.
Existing source guards follow the shipped module links; their assertions remain
intact. Existing Rust tests were not refactored.

Verification: offline Dioxus web asset build, wasm frontend check, 109 UI tests,
all 34 offline checks, the generated-bundle CSS guard, the separate voice UI
source guard and whitespace checks passed. Updated scripts passed syntax checks.
The additional legacy `test-timeline-ruler.mjs` check still fails because it
expects `#f1f3fa`, a light-theme ruler color absent from the original baseline;
its assertion was not weakened. Browser/desktop visual QA was not performed,
and no running app was launched or restarted. This batch is uncommitted.

### ✅ Completed batch 17: capture and floating-overlay styles

`assets/overlays.css` was reduced from 596 production/physical lines to a
3-line entry-point comment. The original rules now live under `assets/overlays/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 194 | `00-capture-selection.css` | Capture backdrop, area selection, handles and confirmation |
| 51 | `01-countdown.css` | Countdown presentation, animation and reduced-motion override |
| 167 | `02-floating-controls.css` | Floating recording controls, delete confirmation and source menus |
| 38 | `03-annotations.css` | Capture-excluded annotation canvas, tools and dark overrides |
| 73 | `04-notifications.css` | Toasts and shared floating-control/notification dark overrides |
| 57 | `05-camera.css` | Camera bubble, shape container queries and controller |
| 16 | `06-responsive.css` | Final narrow-window responsive overrides |

All original nonblank source lines match in their original cascade order;
selectors, declaration order, specificity, animation, pointer behavior and media
queries were not changed. The normalized-source SHA-256 remained
`a5af12bd26f048d6804511589582c8711ca0d327267634810f9892c3512ee32b`.
Shared dark overrides remain after the base rules, rather than being regrouped
across cascade boundaries.

`runtime.rs` registers every module exactly once as a static-head asset and
runtime link. Numeric prefixes preserve the packager's path-sorted order;
the group's existing placement among neighboring stylesheets is unchanged.
There are no CSS import loading chains. A new offline guard checks complete
registration, bounded modules, dark-theme constraints and runtime order. Its
bundle mode also verifies generated HTML order and packaged link availability.
No existing test bodies were changed or refactored, and no full audit was rerun.

Verification: offline Dioxus web asset build, wasm frontend check, 109 UI tests,
all 35 offline checks, editor and overlay generated-bundle CSS guards, script
syntax and whitespace checks passed. No app, browser, recording device or native
window was launched. Desktop capture/overlay visual QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 18: recorder and settings styles

`assets/recorder.css` was reduced from 590 production/physical lines to a
3-line entry-point comment. Original rules now live under `assets/recorder/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 68 | `00-shell.css` | Titlebar, workspace switching and project-opening shell |
| 144 | `01-home.css` | Recorder home, mode/source controls, status and animation |
| 111 | `02-workspace.css` | Recording preview, recorder workspace and shared window chrome |
| 72 | `03-settings.css` | Settings panels, shared custom pickers and cursor/audio controls |
| 25 | `04-source-picker.css` | Capture-source grid, thumbnails and source selection |
| 73 | `05-theme.css` | Existing shared dark-theme overrides in original cascade position |
| 54 | `06-licensing.css` | License settings, activation and export-choice dialog styling |
| 43 | `07-settings-utilities.css` | Feedback form, microphone test/player and final responsive override |

Every original nonblank source line matches in original order, preserving
selectors, declarations, specificity, keyframes and reduced-motion behavior.
The normalized-source SHA-256 remained
`dc6f8d842ad2a59bf3a37065f3e91142eaf02a933a20bc68f9574ede452e707e`.
No licensing, device, recording or project-opening behavior was changed.

Every module remains an explicit static-head asset and runtime stylesheet link,
using numeric prefixes to preserve the packager's path-sorted cascade. Runtime
links remain between the existing base and editor styles without import chains.
Source guards now read the shipped recorder module links; their existing
assertions remain intact. The editor source reader recognizes the full preceding
recorder group. A new offline guard checks complete registration, module size,
dark-theme constraints and order; optional bundle verification checks the actual
generated HTML, neighboring style groups and packaged link availability.

Verification: offline Dioxus web asset build, wasm frontend check, 109 UI tests,
all 36 offline checks, all three stylesheet groups' generated-bundle checks,
updated-script syntax checks and whitespace checks passed. No Rust tests were
refactored. No browser, desktop app or recording device was launched. Desktop
visual QA remains outstanding. This batch is uncommitted; no full audit was rerun.

### ✅ Completed batch 19: recording session helpers

`crates/kelios-engine/src/session.rs` was reduced from 552 to 479
production/physical lines. The session entry point retains capture/audio/camera
startup, encoder/transform readiness, failure cleanup, shared-clock release and
final resource ownership. Focused modules now live under
`crates/kelios-engine/src/session/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 48 | `manifest.rs` | Recording-track registration, waveform summaries and synchronized manifest publication |
| 52 | `zoom_control.rs` | Preset-toggle worker, shared zoom status and clock-based timing |

Canonical comparisons verified both extracted implementations and the retained
session orchestration against the original, allowing only the new module wiring,
helper call and internal visibility needed for compatibility re-exports.
Manifest validation, path checks, waveform error handling, temporary-file naming,
sync/rename publication, worker name, preset behavior and atomic ordering remain
unchanged. The control worker is started at the same point; existing ownership,
cleanup and join paths are preserved. Public entry points and existing tests
were not changed or refactored. No full audit was rerun.

Verification: native engine compilation, 32 native engine library tests, 109 UI
tests, all 36 offline checks and whitespace checks passed without compiler warnings.
Tests did not start a live capture or recording
device. Desktop capture lifecycle/hardware QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 20: recording transform-loop helpers

`kelios-engine/src/recording_loop.rs` was reduced from 686 physical / 614
production lines to 526 physical / 454 production lines. Its existing 72-line
Rust test block remains unchanged and in place, excluded from the size limit.
Focused modules now live under `crates/kelios-engine/src/recording_loop/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 91 | `camera.rs` | Latest-frame PiP preparation, placement and compositing |
| 34 | `demo.rs` | Clock-aligned scripted preset scheduling and stop checks |
| 70 | `interactions.rs` | Drag-button state, normalized coordinates, cursor mapping and event bounds |
| 65 | `preview.rs` | Bounded BGRA-to-RGBA preview conversion and native BGRA descriptors |

The root retains transform startup, readiness signaling, constant-frame-rate
pacing, pause-aware interaction sampling, overlay ordering, preview publication,
encoder backpressure and shutdown. Camera helpers borrow the existing mutable
prepared-frame cache and corner state instead of introducing new owners or locks.
Shared frame-count/duration helpers and compatible entry points remain available.

Canonical-source comparisons verified all four extracted implementations and the
retained orchestration, allowing only module wiring, internal visibility and the
camera helper's explicit borrowed arguments. Camera sizing/caching, focus-based
placement, pixel conversion, event caps, atomic ordering and timestamps are
unchanged. The original test block was checked verbatim. No test bodies or
source-guard assertions were refactored, and no full audit was rerun.

Verification: warning-free native engine compilation, all 32 engine library
tests, 109 UI tests, all 36 offline checks and whitespace checks passed.
No live capture, camera device, browser or desktop app was launched.
Hardware/live-capture QA remains outstanding. This batch is uncommitted.

### ✅ Completed batch 21: engine audio controls and recording finalization

`kelios-engine/src/control.rs` was reduced from 647 physical / 637 production
lines to 245 physical / 235 production lines. Its existing 10-line test-only
clock constructor remains unchanged and in place. The root retains the shared
media clock, toggle-source control, engine resource fields and core live controls.
Focused implementation modules now live under `crates/kelios-engine/src/control/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 165 | `audio.rs` | Microphone lifecycle/device changes and microphone/system mute controls |
| 297 | `finalization.rs` | Ordered shutdown, recording/project assembly, sidecar publication and voice processing |

Methods remain inherent implementations of the same `EngineHandle`, preserving
public entry points and resource ownership without forwarding or extra copies.
Canonical-source comparisons verified both extracted implementations and the
retained root, including unchanged shutdown/join order, capture/pipeline error
precedence, audio draining, raw-project publication before cleanup, original-audio
preservation, camera/annotation sidecars and auto-zoom event bounds.
The existing test-only constructor was checked verbatim; no tests or regression
assertions were changed or moved. No full audit was rerun.

Verification: warning-free native engine compilation, 32 engine library tests,
109 UI tests, all 36 offline checks and whitespace checks passed. No live capture,
recording device, browser or desktop app was launched, and no user recording or
project was changed. Hardware/finalization runtime QA remains outstanding.
This batch is uncommitted.

### ✅ Completed batch 22: camera background-processing helpers

`kelios-cam/src/background.rs` was reduced from 1,259 physical / 755 production
lines to 818 physical / 308 production lines. Its original 504-line test block
remains unchanged and in place; that block and six lines of test-only imports
are excluded from the production count. Public effect/image/settings types,
bounded image loading, worker startup and compositor state remain in the root.
Focused modules now live under `crates/kelios-cam/src/background/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 146 | `inference.rs` | Shared model construction/cache, inference worker and buffer recycling |
| 170 | `mask.rs` | Alpha cleanup, motion-aware stabilization, cached bilinear resize and input preprocessing |
| 154 | `pixels.rs` | Mirroring, mask/color compositing, box blur and cover-image scaling |

Canonical-source comparisons verified all three extractions and the retained
root, allowing only module/import wiring and background-module-only visibility
needed by sibling helpers and existing tests. Model bytes/dimensions, one-second
mask-stall limit, inference cadence, buffer reuse, atomic ordering, compositing
math, image bounds and cached source/mask identity remain unchanged. The original
test block was checked verbatim. Existing safe placeholders and stale-mask
handling remain in the same compositor. No tests or assertions were refactored,
and no full audit was rerun.

Verification: warning-free native engine consumer compilation, 27 camera library
tests passed with the existing synthetic timing probe ignored, 32 engine tests,
109 UI tests, all 36 offline checks and whitespace checks passed. No camera or
capture device, browser or desktop app was started. Live-camera quality and
performance QA remain outstanding. This batch is uncommitted.

### ✅ Completed batch 23: native editor loading helpers

`src-tauri/src/app/commands/editor_loading.rs` was reduced from 661 physical /
604 production lines to 468 physical / 409 production lines. Its original two
test blocks (57 lines) remain unchanged and in place; those blocks and the new
two-line test-only migration-helper import are excluded from the production
count. The root retains session construction, project-path validation/repair,
recording recognition, thumbnail helpers and unchanged Tauri command entry points.
Focused modules now live under `src-tauri/src/app/commands/editor_loading/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 152 | `cache.rs` | Source fingerprints, cache identities, bounded persistence, fallback and migration |
| 136 | `catalog.rs` | Mutation-locked library enumeration, recovery, thumbnails and sorting |

The native crate registers real private modules in `lib.rs`; compatibility
imports preserve the existing crate-root helper paths used by other command
files. No command signatures, registrations or external payloads changed.
Canonical-source comparisons verified both extracted implementations and the
retained root. Canonical-path protections, active-recording checks, mutation
locking, cache size/fingerprint validation, sync/backup/rename rollback and
recovery ordering are unchanged. Existing test blocks were checked verbatim.

Verification: warning-free native shell compilation, the combined-cache
migration test, all three recording-recognition/library-entry tests, 150 project
tests, 109 UI tests, all 36 offline checks and whitespace checks passed. The
background-timeline source guard tolerates formatting whitespace around the
same canvas-reference call; its assertion remains intact. No test bodies were
refactored, no full audit was rerun, and no real user project/recording was opened
or changed. No app or browser was launched. Desktop project-opening/recovery QA
remains outstanding. This batch is uncommitted.

### ✅ Completed batch 24: transaction filesystem and recovery helpers

`src-tauri/src/app/commands/editor_transaction_store.rs` was reduced from 731 to
355 production/physical lines. The root retains transaction/receipt definitions,
store construction and locking, source fingerprinting and the commit sequence.
Focused modules now live under
`src-tauri/src/app/commands/editor_transaction_store/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 160 | `files.rs` | Digests, scoped paths, link/reparse rejection, bounded reads and atomic writes |
| 226 | `recovery.rs` | Journal validation, durable receipts, pending recovery and bounded cleanup |

Private modules are registered in the native crate; compatibility imports retain
the existing filesystem helper paths used by other command files. Recovery
methods remain inherent implementations on the original store with unchanged
resource ownership. Canonical-source comparisons verified both extractions and
the retained root, allowing only module wiring and crate-internal visibility.
Serialized definitions, validation budgets, Windows sharing/write-through flags,
publication boundaries, cancellation checks, receipt-before-cleanup ordering,
orphan retention and external-change conflict errors remain unchanged.

Verification: warning-free native shell compilation, 25 transaction tests passed
with the existing subprocess helper ignored in normal discovery, 150 project
tests, 109 UI tests, all 36 offline checks and whitespace checks passed. The
transaction suite includes its existing commit-boundary/process-crash recovery,
write/rename faults, corruption, cancellation and Windows locking cases using
temporary fixtures. Its test source remains unchanged; no tests or assertions
were refactored. No full audit was rerun, no desktop app/browser was launched,
and no real user projects or recordings were changed. Production-storage and
power-loss hardware QA remain outstanding. This batch is uncommitted.

### ✅ Completed batch 25: native mutation persistence and history helpers

`src-tauri/src/app/commands/editor_mutation.rs` was reduced from 718 physical /
693 production lines to 398 physical / 373 production lines. Its existing
25-line deletion/export-protection test block remains unchanged and in place.
The root retains Tauri command entry points, deletion safeguards, operation-batch
validation and commit orchestration. Focused modules now live under
`src-tauri/src/app/commands/editor_mutation/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 196 | `project_files.rs` | Name validation, project rename/rollback and manifest/cache persistence |
| 132 | `labels.rs` | Existing user-facing edit-history labels |
| 130 | `history.rs` | History snapshots and single-/multi-step undo/redo persistence |

Private module registration and compatibility imports preserve helper paths and
command signatures. Canonical-source comparisons verified all three extractions
and the retained root; revision/session checks, mutation/history locking,
external-manifest checks, publication-before-history updates, rename rollback,
licensing gates and deletion/export protection remain unchanged. Existing test
code was checked verbatim, not refactored. The voice-cleanup source guard allows
formatting whitespace around the same cleanup call without changing its meaning.

Verification: warning-free native shell compilation, the deletion/export
protection test, 25 transaction tests (one subprocess helper ignored in normal
discovery), 150 project tests, 109 UI tests, all 36 offline checks and whitespace
checks passed. No full audit was rerun; no real recording/project was renamed,
deleted or edited, and no app/browser was launched. Desktop mutation/history QA
remains outstanding. This batch is uncommitted.

### ✅ Completed batch 26: batch export workers and social previews

`src-tauri/src/app/commands/editor_batch_export.rs` was reduced from 667
production/physical lines to 427 physical / 425 production lines, excluding a
two-line test-only compatibility import. Queue/status definitions, preparation,
retry selection and Tauri entry points remain in the root. Focused modules now
live under `src-tauri/src/app/commands/editor_batch_export/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 111 | `worker.rs` | Source-leased rendering, panic isolation and coordinated serial queue execution |
| 156 | `social.rs` | Authorized/licensed social previews, source leases and temporary preview cleanup |

The social-preview command forwards the original arguments to its extracted
async implementation without changing command signatures or payloads. The queue
uses the same blocking worker and moves the same owned handles into a helper,
without new scheduling or synchronization. Canonical comparisons verified both
extractions and retained orchestration, including licensing/branding policy,
source leases, cancellation checks, coordinator lock scope, job status/error
publication, serial order and final completion signaling.

Verification: warning-free native shell compilation, four relevant creator
qualification tests, 76 encoder library tests (3 ignored), 109 UI tests, all
36 offline checks, unchanged batch-source boundary assertions and whitespace
checks passed. Rendering tests used synthetic temporary media and verified source
preservation, job failure isolation, cancellation and exact failed-job retries.
Branding and creator source guards now include the extracted files; their
assertions remain intact, and no behavioral tests were refactored or moved.

The full five-test creator group still fails its existing captions source guard:
it expects `!approve_cloud_audio`, absent from the committed baseline captions
file as well. That assertion was not weakened; the other four tests were also
rerun separately with this known failure excluded. No full audit was rerun, no
real projects/media were exported or changed, and no app/browser was launched.
Desktop queue/preview QA remains outstanding. This batch is uncommitted.

### ✅ Completed batch 27: native state behavior helpers

`src-tauri/src/app/core/state.rs` was reduced from 524 to 354
production/physical lines. The root retains `AppState`, all state/payload
definitions, camera-preview shutdown and common path/gain helpers. Focused
implementation modules now live under `src-tauri/src/app/core/state/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 57 | `history.rs` | Project-scoped history reset, bounded undo/redo and step restoration |
| 115 | `audio_meters.rs` | Microphone/system meter defaults, configuration, pause/resume and gain-clamped levels |

All state tuple positions, field types, serde attributes and resource owners
remain in the root. Methods remain inherent implementations on the original
types, with only crate-internal visibility adjustments needed by existing
callers. Canonical-source comparisons verified both extracted implementations
and retained root. Defaults, meter restart/stop conditions, history eviction,
project switching and undo/redo order are unchanged. Native module registration
does not add new state instances, wrappers, threads or locks.

Verification: warning-free native shell compilation, 25 transaction tests (one
subprocess helper ignored in normal discovery), 150 project tests, 109 UI tests,
all 36 offline checks and whitespace checks passed. Existing test code and
assertions were not changed or moved; no full audit was rerun. No audio meter,
recording device, desktop app or browser was started, and no user projects were
changed. Live meter/device lifecycle QA remains outstanding. This batch is
uncommitted.

### ✅ Completed batch 28: native media, recording and element import workers

`src-tauri/src/app/commands/editor_import.rs` was reduced from 781 physical /
634 production lines to 558 physical / 411 production lines. All original test
blocks and the test-only shape helper (147 lines total) remain unchanged and in
place, excluded from the production limit. The root retains command entry points,
SVG/text generation, import-directory helpers and filename normalization.
Focused modules now live under `src-tauri/src/app/commands/editor_import/`:

| Production / physical lines | Module | Responsibility |
| ---: | --- | --- |
| 166 | `media.rs` | Validated media/audio import, companion audio, append and persistence cleanup |
| 347 | `recording.rs` | Source-recording validation, fingerprint checks and owned staging-directory rollback |
| 227 | `elements.rs` | Element/text artwork creation, replacement, revision publication and history |

Private module registration and compatibility imports retain existing helper
paths and command signatures. Canonical-source comparisons verified all three
extractions and the retained root. Source/path protections, file limits, source
fingerprints, track/camera/audio mapping, staged ownership, persistence-before-keep
ordering, element validation and revision/history publication remain unchanged.
The original tests and helper were checked verbatim, not refactored or moved.

Verification: warning-free native shell compilation, both recording-import
tests, the styled-text test, all three text-element tests, 150 project tests,
109 UI tests, all 36 offline checks and whitespace checks passed. Recording
tests used synthetic temporary media and verified independent track export,
camera pixels, source-byte preservation, reopening and staging rollback.
Source-wiring guards follow the actual native module registrations and accept
formatting whitespace without removing their assertions; the persistence-order
guard also explicitly requires that its searched call exists.

No full audit was rerun, no real user media/projects were imported or changed,
and no app/browser was launched. Desktop file-dialog and import-interaction QA
remains outstanding. This batch is uncommitted.

### ✅ Completed batch 29: narration application worker

`src-tauri/src/app/commands/editor_narration.rs` was reduced from 574 physical /
514 production lines to 427 physical / 367 production lines. Its original
60-line narration-preview test block remains unchanged and in place. The root
retains job definitions, synthesis, preview validation, cancellation/status and
Tauri command entry points. The 159-line
`src-tauri/src/app/commands/editor_narration/application.rs` owns the original
blocking application work and its unpublished-file cleanup guard.

The existing apply command keeps its trusted-window check and blocking task,
moving the same request and app handles into the helper. Canonical comparisons
verified the extracted implementation and retained root. Job selection, preview
rejection, cancellation, project/revision checks, owned file creation, scoped
destinations, caption-voice installation, source-retention boundary and history
publication order remain unchanged. The original test block was checked verbatim.

Verification: warning-free native shell compilation, both narration-preview
tests, 150 project tests, 109 UI tests, all 36 offline checks and whitespace
checks passed. Source-wiring guards follow actual native module registrations
and accept formatting whitespace while retaining their existing assertions.
No test bodies were refactored or moved; no full audit was rerun. No live voice
synthesis, app/browser launch or user-project/media change was performed.
Desktop narration/application QA remains outstanding. This batch is uncommitted.

### ✅ Completed batch 30: recording camera control workers

`src-tauri/src/app/windows/controls.rs` was reduced from 607 to 454 production /
physical lines. The 187-line `src-tauri/src/app/windows/controls/camera.rs`
owns the camera enable/device blocking workers and their runtime configuration
and preference-persistence helpers. The native shell explicitly registers the
module; existing Tauri command entry points remain in the original file.

Canonical comparisons verified the extracted implementation and retained root
against the original source, allowing only extraction and rustfmt formatting.
Licensing checks, blocking task boundaries, generation allocation, transition
locks, preview/engine attachment order, capture exclusion, window positioning,
preference writes and error handling remain unchanged. No test code was moved,
refactored or weakened; no full audit was rerun.

Verification: warning-free native shell compilation, three camera-preference
tests, five floating-toolbar geometry tests, 109 UI tests, all 36 offline checks
and whitespace checks passed. No app was launched, device opened or user project
changed. Live recording/camera switching and window QA remain outstanding.
This batch is uncommitted.

### ✅ Completed batch 31: recording finalization and discard filesystem boundary

`src-tauri/src/app/commands/recording.rs` was reduced from 666 physical /
590 production lines to 561 physical / 485 production lines. Its original
76-line startup test block remains unchanged and in place. The 112-line
`src-tauri/src/app/commands/recording/finalization.rs` owns the existing async
stop implementation and discarded-output filesystem helper. The native shell
registers the module, while the original Tauri stop command forwards to it.

Canonical comparisons verified both the retained root and extracted source.
Startup reservation and publication, async/blocking boundaries, storage guard
lifetime, engine shutdown, window cleanup, meter restoration, editor preservation,
completion notification and canonical-path deletion protections are unchanged.
The workspace source guard reads both production files with all existing
assertions retained. No test bodies were moved or refactored; no full audit
was rerun.

Verification: warning-free native shell compilation, all three startup tests,
109 UI tests, all 36 offline checks and whitespace checks passed. No app,
capture device or real project was opened; no recordings were deleted.
Live recording stop/discard and desktop QA remain outstanding. This batch
is uncommitted.

Subsequent user-requested removal of app recording function-key shortcuts
reduced the root to 557 physical / 481 production lines. App recordings now
always select `ToggleSource::None`; on-screen zoom controls and Auto-Zoom remain
independent. The separate developer spike harness retains its explicit live
hotkey mode. Regression assertions prevent app hotkey registration returning.

### ✅ Completed batch 32: analysis range mapping and session validation

`src-tauri/src/app/commands/editor_ai_analysis.rs` was reduced from 583 physical /
505 production lines to 492 physical / 414 production lines. Its original
78-line test block remains unchanged and in place. The 92-line
`src-tauri/src/app/commands/editor_ai_analysis/range.rs` owns range-to-source
mapping and current-session validation. The native shell registers the module
and imports its two helpers; command entry points and orchestration remain in
the original file.

Source comparisons verified the extraction without implementation changes.
Identifier limits, tick validation, clip/source bounds, speed mapping, modality
checks, cancellation, recording/export exclusion and revision validation retain
their existing order and behavior. Analysis approval, provider calls, cache,
file leases and publication logic were not changed. No tests were moved,
refactored or weakened, and no full audit was rerun.

Verification: warning-free native shell compilation, all three analysis tests,
150 project tests, all 36 offline checks and whitespace checks passed. No app,
provider request, capture device or real user project was opened. Desktop
analysis QA remains outstanding. This batch is uncommitted.

### ✅ Completed batch 33: licensing secure cache and local verification

`src-tauri/src/app/licensing/mod.rs` was reduced from 771 physical / 602
production lines to 632 physical / 461 production lines. Its original 167-line
inline test block and test-only qualification registration remain in place.
The two new test-only import lines are also excluded from production counts.
The 145-line `src-tauri/src/app/licensing/local_state.rs` owns installation-key
decoding, secure-cache load/save, clock rollback detection and local snapshots.
The parent retains runtime ownership, public service methods and network logic.

Source comparisons verified the extraction. Seed validation and zeroization,
cache schema validation, pinned receipt verification, expiry/rollback handling,
terminal revocation and feature derivation retain their existing behavior.
No network contract, request, retry, refresh or activation logic was changed.
No tests were split or moved and no full audit was rerun. One qualification
assertion was updated for the preceding user-requested removal of app hotkeys:
it now requires unconditional `ToggleSource::None` and rejects `Hotkeys`, rather
than expecting the removed conditional Smart Zoom binding. All other assertions
remain intact, and the inline test block was checked verbatim.

Verification: warning-free native shell compilation, 21 licensing tests,
109 UI tests, all 36 offline checks and whitespace checks passed. The existing
live activation test remains ignored; no customer credentials, network calls,
secure-store writes or app launch were performed. Installed-app licensing QA
remains outstanding. This batch is uncommitted.

### ✅ Completed batch 34: offline speech bundle validation and alignment

`src-tauri/src/app/speech/mod.rs` was reduced from 1,063 physical / 640
production lines to 858 physical / 434 production lines. All original inline
tests and test-only helpers remain unchanged and in place; the additional
test-only SHA-256 import attribute is excluded from production counts.
The 86-line `src-tauri/src/app/speech/bundle.rs` owns bundle schema, required-file
and path validation, cancellation checks and integrity hashing. The 138-line
`src-tauri/src/app/speech/alignment.rs` owns recognition-result schema, VAD range
parsing and token-to-word timing. Recognition, voice synthesis, process cleanup,
bounded output capture and worker deadlines remain in the parent.

Source comparisons verified the retained root and extracted implementations;
the original main test block was checked verbatim. Model/version pins, hash and
path checks, error messages, sample/tick conversion, speech boundary handling,
punctuation joining, silence preservation and invalid-alignment rejection are
unchanged. Existing source guards now follow the registered speech modules
without weakening assertions. No tests were split or moved and no full audit
was rerun.

Verification: warning-free native shell compilation, nine speech tests,
150 project tests, all 36 offline checks and whitespace checks passed. Six
existing model/media-dependent speech tests remain ignored. No real model
inference, network request, user-media access or app launch was performed.
Packaged-model transcription/synthesis and desktop QA remain outstanding.
This batch is uncommitted.

### ✅ Completed batch 35: proposal compilation and transactional application

`src-tauri/src/app/commands/editor_proposals.rs` was reduced from 977 to 491
production / physical lines. The 310-line
`src-tauri/src/app/commands/editor_proposals/compilation.rs` owns symbolic
reference resolution, bounded step compilation and changed-field calculation.
The 209-line `src-tauri/src/app/commands/editor_proposals/application.rs` owns
the original async application implementation. The native shell registers both
modules and retains compiler helper imports for existing callers. The original
Tauri apply command forwards its unchanged arguments and result to the helper.

Source comparisons verified the extraction. Trusted-window validation,
blocking-task and mutation-lock boundaries, revision/approval checks, durable
transaction recovery, receipt replay, generated assets, history publication
and error paths retain their existing order and behavior. Preparation and
cancellation commands remain in the root. No test bodies were changed or moved
and no full audit was rerun. The transition source guard follows registered
proposal modules with its original assertion intact.

Verification: warning-free native shell compilation, 25 transaction tests,
three AI tool tests, 21 licensing tests, all 36 offline checks and whitespace
checks passed. The transaction subprocess helper and live licensing fixture
remain ignored in normal discovery; the transaction parent still exercises its
crash helper. No app launch, provider request or real user-project change was
performed. Desktop proposal review/apply QA remains outstanding. This batch
is uncommitted.

### ✅ Completed batch 36: AI sandbox, request execution and proposal review

`src-tauri/src/app/commands/ai_editor.rs` was reduced from 1,221 physical / 942
production lines to 658 physical / 379 production lines. Its original 279-line
test block remains unchanged and in place. New focused modules are:

- `ai_editor/sandbox.rs`: 125 lines, owning sandbox state and validated dispatch.
- `ai_editor/request.rs`: 227 lines, owning the existing async request execution.
- `ai_editor/review.rs`: 252 lines, owning proposal validation, native diffs,
  review/preview generation and scoped undo.

The native shell registers these modules; original Tauri entry points retain
their signatures and forward to the extracted implementations. The two root
imports needed only by existing tests are test-gated. Canonical source
comparisons verified all extracted implementations and the retained root, and
the original test block was checked verbatim. Sandbox fields and dispatch are
parent-visible only, preserving internal initialization and tests without a
public API.

Trusted-window and ownership checks, approved transcript scope, credential and
revision validation, watcher cancellation, request deadlines, stream callbacks,
provider payloads, candidate revalidation, preview cache and cleanup, native
review pagination and history publication are unchanged. No tests were moved
or weakened, no full audit was rerun and no API contract was changed.

Verification: warning-free native shell compilation, six AI editor tests,
25 transaction tests, 21 licensing tests, all 36 offline checks and whitespace
checks passed. Existing transaction-helper and live-licensing ignores remain
unchanged. No app, customer credential or real project was opened and no live
or simulated provider request was run. Live provider lifecycle and desktop
review/preview QA remain outstanding. This batch is uncommitted.

### ✅ Completed batch 37: provider error, model and response validation

`src-tauri/src/app/ai/provider.rs` was reduced from 1,110 physical / 684
production lines to 891 physical / 461 production lines. Its original 416-line
main test block and other test-only transport sections remain unchanged and
in place. Four new test-only import lines are excluded from production counts.
New focused modules are:

- `provider/errors.rs`: 51 lines, owning safe error classification and retry delays.
- `provider/models.rs`: 90 lines, owning model-limit schema, metadata validation
  and bounded pricing parsing.
- `provider/responses.rs`: 118 lines, owning bounded readable-thinking extraction,
  response validation and synthetic tool-call validation.

Canonical comparisons verified all extracted implementations and the retained
root, and the original main test block was checked verbatim. Existing response
helper re-exports retain their caller-facing visibility. Transport/client setup,
endpoints, HTTP execution, cancellation, budget accounting, discovery and probe
orchestration remain in the root. Request payloads, model matching, privacy
error categorization, retry policy, reasoning continuity and malformed/refused
response handling are unchanged. No API contract or test bodies were changed,
and no full audit was rerun.

Verification: warning-free native shell compilation, wasm UI compilation,
eight non-HTTP provider tests, 12 AI contract tests, all 36 offline checks and
whitespace checks passed. The five existing HTTP fixture tests were explicitly
filtered out, not changed or ignored in source; no simulated or live provider
traffic was exercised. No customer credential, real user project or app launch
was used. HTTP integration, live-provider and desktop QA remain outstanding.
This batch is uncommitted.

### Below the limit after excluding tests

The following mixed files do **not** require refactoring under the clarified
rule: their production portions are below 500 lines. Their test code may remain
where it is.

| Production lines | Physical file lines | File |
| ---: | ---: | --- |
| 436 | 1,687 | `crates/kelios-encode/src/editor_export.rs` |
| 276 | 557 | `crates/kelios-project/src/selection.rs` |
| 266 | 698 | `crates/kelios-project/src/video_effect_scopes.rs` |
| 385 | 677 | `src-tauri/src/app/ai/planner.rs` |
| 346 | 530 | `src-tauri/src/app/ai/streaming.rs` |
| 461 | 502 | `src-tauri/src/app/commands/workspace.rs` |
| 345 | 594 | `src/app/components/workspace_switcher.rs` |

Dedicated test files such as `kelios-project/src/tests.rs`,
`editor_export_audit_tests.rs`, `editor_transaction_tests.rs`,
`kelios-ai-contract/src/tests.rs` and `editing_overlays_tests.rs` are excluded
entirely, not refactoring targets.

In particular, the previous claim that `workspace_switcher.rs` violated the rule
because it grew to 594 total lines is withdrawn: it has 345 production lines.

## Production refactoring priorities

### 1. Editor preview, playback, panels and timeline

- `editor_preview.rs`: completed in batch 2 above.
- `editor_playback.rs`: completed in batch 3 above.
- `editor_tools_panel.rs`: completed in batch 1 above.
- `editor_timeline.rs` and `editor_timeline_tracks.rs`: completed in batch 4 above.
- `editor_commands.rs` and `editor_ai_chat.rs`: completed in batches 5 and 6 above.
- `timeline_selection.rs`: completed in batch 7 above.
- `annotation_overlay.rs`: completed in batch 8 above.

### 2. Project edits, models and export graph

- `edits.rs`: completed in batch 11 above.
- `kelios-project/src/lib.rs`: completed in batch 12 above.
- `src/app/state/models.rs`: completed in batch 10 above.
- `editor_export_graph.rs`: completed in batch 13 above.
- `auto_zoom.rs`: completed in batch 14 above; tests remain in place.

### 3. Native services and recording/camera lifecycle

- `kelios-ai-contract/src/lib.rs`: completed in batch 15 above.
- `kelios-engine/src/session.rs`: completed in batch 19 above.
- `kelios-engine/src/recording_loop.rs`: completed in batch 20 above; tests remain in place.
- `kelios-engine/src/control.rs`: completed in batch 21 above; test-only clock helper remains in place.
- `kelios-cam/src/background.rs`: completed in batch 22 above; existing tests remain in place.
- `editor_loading.rs`: completed in batch 23 above; existing tests remain in place.
- `editor_transaction_store.rs`: completed in batch 24 above; existing transaction tests remain unchanged.
- `editor_mutation.rs`: completed in batch 25 above; existing deletion-protection test remains in place.
- `editor_batch_export.rs`: completed in batch 26 above; existing source guards follow extracted workers.
- `src-tauri/src/app/core/state.rs`: completed in batch 27 above; state layouts and defaults are unchanged.
- `editor_import.rs`: completed in batch 28 above; original tests and test-only shape helper remain in place.
- `editor_narration.rs`: completed in batch 29 above; existing narration-preview tests remain in place.
- `src-tauri/src/app/windows/controls.rs`: completed in batch 30 above; camera workers retain their original lifecycle boundaries.
- `src-tauri/src/app/commands/recording.rs`: completed in batch 31 above; original startup tests remain in place.
- `editor_ai_analysis.rs`: completed in batch 32 above; original analysis tests remain in place.
- `src-tauri/src/app/licensing/mod.rs`: completed in batch 33 above; inline tests remain in place and network logic is unchanged.
- `src-tauri/src/app/speech/mod.rs`: completed in batch 34 above; original tests and test-only helpers remain in place.
- `editor_proposals.rs`: completed in batch 35 above; compiler and transaction tests remain unchanged.
- `ai_editor.rs`: completed in batch 36 above; original sandbox, review and ownership tests remain in place.
- `src-tauri/src/app/ai/provider.rs`: completed in batch 37 above; original tests and transport behavior remain unchanged.
- Separate AI command lifecycle, proposal handling, transport and parsing.
- Separate transcription/alignment, synthesis, bundle checks and worker execution.
- Keep native loading/import, mutation/history, transactions/recovery and export
  queue responsibilities distinct.
- Split licensing, shared state and recording/camera code around real resource
  ownership. Avoid arbitrary fragments sharing all internals.

### 4. UI stylesheets

`assets/editor.css`: completed in batch 16 above. `assets/overlays.css`: completed
in batch 17 above. `assets/recorder.css`: completed in batch 18 above. All three
inventoried stylesheets are below the limit, with focused modules preserving
stylesheet order, specificity, shared tokens and reduced-motion behavior.

Dense one-line formatting must not be used to disguise complexity.

## Enforcement and implementation plan

1. Record the clarified production-only rule in project instructions.
2. Add a source-size guard that excludes dedicated tests and inline test-only
   sections. A mixed file must not fail solely because of its tests.
3. Refactor the production targets above in small, behavior-preserving batches;
   aim for 250–400 production lines per module.
4. Enforce a strict failure at 500+ production lines after the backlog is cleared.
5. Do not refactor, remove, compress or relocate testing code merely to pass the
   limit. Tests may run to verify production changes; that is separate from
   refactoring the tests themselves.

## Verification for future production refactoring

- Native and wasm frontend compilation and existing regression tests.
- Export pixels/audio/duration, source preservation and undo/redo checks.
- Desktop verification of panel sliding, shared Padding, preview seeking/replay,
  filters, transitions, glass background, density and window opening.
- Appropriate platform/hardware checks for capture/camera changes.

All 38 entries in the original production-refactoring inventory are complete.
This closes the recorded backlog, not a fresh full-repository audit. Automated
source-size enforcement and the outstanding integration, desktop and hardware
verification listed above remain separate work.
