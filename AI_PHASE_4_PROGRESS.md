# Phase 4 — Explicit instruction editing

Date: October 9, 2026. Status: **IMPLEMENTED LOCALLY — packaged-app/live-model acceptance still open.**

## Implemented flow

The existing Assistant panel now has connection setup and an editing-request
view. Enter an instruction, approve the disclosed structural context and
charges, optionally approve a selected transcript interval, and Send. There is
no automatic Apply. A completed request either produces a native-reviewed
proposal or a text-only explanation/question explicitly labeled as no changes.

Review shows paginated native field differences, old/new duration, predicted
Canvas dimensions, generated asset count, affected tracks and linked-track/
session-only Undo warnings. Model prose is separate and rendered as plain text,
not remote Markdown/HTML. Provider-reported route/token/cost information is
labeled; missing usage remains unknown, not zero.

Explicit actions: Cancel active request, Discard proposal, Regenerate with fresh
consent, Compare preview/Show original, Apply after review acknowledgment, and
Undo this proposal when it is still the latest applied revision. Normal History
remains available after other edits. Each request uses the current project and
instruction; no saved conversation or previous private context is forwarded.

## Native request and trust boundaries

- Only the trusted Windows main-editor window can start planning/review/
  comparison/Undo commands. A current native revision and explicit structural
  permission are mandatory. Recording and active export conflicts are refused
  natively. The saved connection must have a fresh successful probe.
- One native-owned request slot; native UUID, one-use start, expected revision,
  configuration generation, secure-credential fingerprint, deadline and cancel
  flag. Editor/project/revision/model/key changes cancel or invalidate owned
  work. The UI independently guards late responses with request identity and
  an owner epoch, including cancellation before the begin reply arrives.
- The edit queue is flushed and its authoritative snapshot refreshed before
  Send. Queue serialization is released before networking. Apply/Undo briefly
  coordinate with that queue; no global editor/recorder busy flag is used.
  Native revision refresh now updates even when the project data matches the
  last queued mutation, preventing stale requests after manual edits.
- Source fingerprinting is streamed with Windows read-only leases. No recording
  is loaded into memory for cloud context. Context preparation has a 30-second
  deadline; planning has a 120-second deadline. Final native preparation
  revalidates the base fingerprint and exact simulated candidate.
- All execution uses registered typed tools/local validators/shared editing
  operations. The registry is now capability version 2 with 38 tools: the
  original 37 plus a read-only `select_tools` protocol control. It exposes up
  to eight registered definitions for the next round; this never grants
  permissions, new capabilities, filesystem access or Apply authority.
- Definitions are sent every round. Complete bounded assistant tool-call/
  opaque reasoning messages and matching tool IDs remain intact. Parallel
  response calls execute in stable native order against the evolving candidate.
  Unknown/unadvertised/replayed/partial calls fail before publication.
- Maximums: 8 inference rounds, 32 total calls, 64 KiB arguments/call, 512 KiB
  aggregate arguments, 8 MiB provider responses, 4,096 completion tokens per
  generation (or smaller model limit). Serialized context is conservatively
  bounded to half the verified context and a 32,000-token ceiling using a byte/
  envelope upper bound, not an exact tokenizer or monetary guarantee. Large
  requests fail explicitly; no silent truncation/model fallback occurs.
- Planning edits only an in-memory candidate. Reads see that candidate and
  validated pending aliases/timing. Base-range cuts are compiled descending
  before other operations; other positions use candidate time. Invalid later
  operations abort the request, not a silently applied partial subset.
- Transcript/caption content defaults off. Grants bind to the request, native
  revision/configuration and approved original word identities/range. After
  cuts/moves/speed, reads project only those approved words into candidate time;
  unapproved words cannot enter a widened range. Linked-word removal uses the
  original permission bounds. Permission/instruction changes discard unapplied
  requests/proposals; a model cannot grant itself consent.
- No frame, audio-analysis, whole-video, notes/teleprompter, clipboard, private
  path/name or arbitrary-file tools. Geometry is disclosed in structural
  consent. Visual observations/transcription/audio cleanup cannot be claimed
  from metadata-only context. Unavailable capabilities are enumerated, not
  simulated with invented edits.

## Comparison and Apply

- Comparison uses a separate read-only preview session, not the editor's live
  session. Native staged PNGs are embedded as bounded data URIs; comparison
  itself publishes no files/assets/manifest and grants no broader file scope.
  Other paths retain the normal authorized file resolver. Generated render
  bytes are cached during simulation and temporary renderer files are removed.
- A reusable settings slider selects a paused comparison frame across the
  candidate duration. Starting normal playback or saving an ordinary edit
  restores the committed preview. Closing comparison leaves the saved project
  and its ordinary playhead unchanged. Element dragging is disabled only in
  the read-only preview, not across editor controls.
- Compare/Apply/Undo remap the playhead through surviving source frames where
  possible, rather than just clamping the old timeline position after a cut or
  speed change. Deleted source positions map to the nearest surviving interval.
- Native proposals retain exact candidates/generated bytes, opaque one-use
  approval, base revision/fingerprint, configuration and credential ownership.
  Apply rechecks all of them and refuses export/recording conflicts. Models
  never receive approval tokens. Publication uses the existing atomic journal,
  immutable assets, receipts and grouped history. Receipt replay cannot repeat
  an edit; pending receipt finalization is disclosed instead of suggesting a
  blind retry. Proposal-specific Undo refuses to undo intervening manual edits.

## Verification evidence

- Full workspace rerun: **315 passed**, 2 ignored entries (crash helper executed
  by its parent; large export resource fixture not rerun).
- New native planner tests: localhost multi-round/parallel tool exchange,
  deferred schemas, privacy flags and call-ID/reasoning continuity; forbidden,
  unadvertised, duplicate and partial calls; conservative budgets and unknown
  usage. No production credential or real model was used by these tests.
- Native engine tests: evolving reads without disk/source mutation; invalid
  operation rollback; transcript canary exclusion after cuts; cached PNG
  rendering without publication; native diff pagination; bad ranges and
  native revision/configuration/workspace owner rejection.
- Frontend helper tests: surviving-source playhead mapping through cut/speed/
  Undo and bounded plain-text metadata formatting. Existing renderer/state
  tests and export regression fixtures remain passing.
- Release/frontend checks passed during implementation; the final packaged
  build result is recorded below when available. A compilation pass is not
  live UI/provider acceptance.
- `cargo clippy -p kelios --lib --no-deps` completed with the seven previously
  recorded transaction/mutation style/API warnings; the new planner warning
  was resolved. This is not claimed as a warning-free whole-workspace lint pass.
- The packaged build's `dx bundle --release` frontend stage passed. Native
  compilation/package completion is not inferred from that stage alone.
- Browser skill setup/recovery returned no connected browser (`[]`). No native
  desktop screenshot/interaction verification or live-model editing is claimed.

### Export concurrency defect discovered during this verification

One full run failed two export fixtures with a mixed FFmpeg filter script.
Production export workspaces used clock/PID names plus `create_dir_all`, which
can accept the same directory concurrently. Export workspaces and audit fixture
roots now use atomically reserved `tempfile` directories. A 32-concurrent-
workspace regression verifies isolated filter files and owned cleanup. The
encode suite passed 39 tests (one resource fixture ignored), and the complete
315-test rerun passed. The failed run is not counted as evidence of success.

## Remaining Phase 4 acceptance

### Packaged build result

`cargo tauri build` completed successfully, including release frontend,
optimized native executable, MSI and NSIS packaging. Artifacts:

- `target/release/kelios.exe` — 66,802,176 bytes.
- `target/release/bundle/msi/kelios_0.1.0_x64_en-US.msi` — 344,621,056 bytes.
- `target/release/bundle/nsis/kelios_0.1.0_x64-setup.exe` — 313,040,869 bytes.

NSIS SHA-256: `98CB5B843D27A6C31C7B6F17890A9E661604709E1DE61EEA2B0818D256856E85`.

These are build results, not installation/runtime or live-model acceptance.
This new package supersedes the earlier Phase 1 installer for testing the
Phase 4 UI and native commands. No installation was performed by the agent.

### Checks still to run

- [ ] Live selected-model requests for precise cuts/speed/Canvas/enhancements,
  text/shapes, audio controls, captions and zoom/camera/drawing edits; confirm
  actual native review, comparison and exported effects after Apply.
- [ ] Packaged app: Send → review → Compare → Show original → Apply → Undo;
  saved project unchanged before Apply and exactly one grouped Undo afterward.
- [ ] Cancel before/during requests; revoke transcript permission; modify a
  slider while planning; switch projects/close editor/change model/key. No late
  response or stale proposal may update/apply to the wrong project.
- [ ] Keyboard/focus, compact/maximized window, light/dark and high-DPI review
  usability. Browser discovery failure does not count as passing this gate.

Use your configured key through the app's consent UI, not in chat. Report model
ID, displayed route, build mode and scenario outcome without credentials. The
Phase 3 connection signoff is not a Phase 4 editing-model/desktop signoff.

## Reference

[OpenRouter client-tool protocol](https://openrouter.ai/docs/guides/features/tool-calling)
documents tool definitions on every round, corresponding tool-call/result IDs,
and handling multi-tool responses. Local validation/authorization remains the
Kelios boundary regardless of model behavior.
