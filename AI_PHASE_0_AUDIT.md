# AI editing — Phase 0 audit and scope decisions

Date: October 8, 2026 (Asia/Manila)

Baseline application commit: `49c445e`. See `AI_ACCEPTANCE_RESULTS.md` for current runs and the test-only correction made during this audit.

Status: scope/inventory audit complete; production acceptance remains open. This document does not enable AI or certify a provider/model.

## Confirmed product decisions

- First provider: **OpenRouter**, using the user's OpenRouter API key.
- First supported platform: **Windows only**. The inspected test host is Windows 11 Pro, version 10.0.26300. This is one host, not the entire release support matrix.
- Model ID: **editable by the user**, not hardcoded or selected on their behalf. No model has been live-qualified yet.
- API-key and model fields belong in the assistant's setup UI, implemented in Phase 3. Phase 0 documents their contract without creating nonfunctional controls.
- Local projects/configuration/history; no Supabase, account service, or Kelios-hosted backend.
- Cloud inference is not offline. Only approved context is sent to OpenRouter and its selected inference route.
- AI proposals require review and explicit Apply; one Undo reverses one batch.
- Speed is whole-primary-video-track only. Internal `SetClipSpeed` is not a product permission.
- Recorder controls, private notes, teleprompter scripts, credentials, and developer capture overrides are outside AI editing access.
- Runtime capability checks govern user-selected models; release evidence must name the actual models/routes tested, not claim all OpenRouter models work.

## Deliverables

- `AI_CAPABILITIES.md`: manual-control inventory, native-only operations, passive recording layers, and AI exclusions.
- `AI_OPENROUTER_SETUP.md`: user-editable setup contract, adapter requirements, request/resource ceilings.
- `AI_PRIVACY.md`: local retention specification, outgoing context permissions, consent copy.
- `AI_ACCEPTANCE_RESULTS.md`: actual test results, unresolved checks, and evidence requirements.
- Updated `AI_EDITING_PRODUCTION_PLAN.md`: selected provider/platform and truthful phase status.

The capability document is a source-audited specification. It must be generated from the executable registry in Phase 2 to avoid future divergence.

## Findings requiring work before AI mutation access

### P0-01 — No authoritative native revision/epoch

`EditorSession` in `src-tauri/src/app/core/state.rs` contains output path, project, asset paths, source aspect, and recovery notice. It has no native revision or session epoch. The UI queue's revision is local frontend state. The current single-edit project-path check prevents some cross-project edits but does not reject stale edits within the same project.

Required: shared native identity/revision/fingerprint, every mutation increments it, stale proposals fail under the same commit coordinator. Owner: Phase 1.

### P0-02 — Single-edit transactions are not atomic AI batches

`ProjectManifest::apply_edit` clones and validates a single operation before replacement. `apply_editor_edit` persists one edit and pushes one history entry. There is no proposal store, batch simulation, user-approved candidate hash, or idempotent Apply receipt.

Required: all-or-nothing validated batches, one Undo/Redo entry, symbolic result references, durable receipts/recovery. Owner: Phase 1.

### P0-03 — Mutation paths do not share one serialization boundary

Ordinary edits acquire history coordination before reading the session. Import and transcript commands read/simulate/persist before acquiring history, and Undo reads a session snapshot before acquiring history. Their differing boundaries create a stale-snapshot/lost-update risk. This is a source-inspection finding, not a claimed reproduced race.

Required: one documented native mutation coordinator covering imports, text creation, captions/transcripts, history, manual edits, AI batches, and project switches. Add concurrent fault tests. Owner: Phase 1.

### P0-04 — Generated assets already use versioned files; batch staging is missing

`create_editor_element` renders a new nonce-named PNG and asset ID, then points the text clip at that new asset. It does not overwrite the old text file. Preserve this useful behavior; do not replace it with in-place generation. Publication and history are still not part of an AI multi-file transaction/recovery protocol.

Required: stage/publish immutable assets as a batch, retain history references, recover partial publication, clean only unreferenced transaction artifacts. Owner: Phase 1.

### P0-05 — Full-access gaps are real, not registry paperwork

Manual zoom-block editing is not present in the inspected operation enum/editor control call sites. Camera shapes and drawing sidecars are rendered, but their existence does not constitute complete undoable editor mutation APIs. Loudness balancing/ducking are not established operations. Transitions are explicitly rejected by `apply_editor_edit`.

Required: blocked registry entries, truthful UI/help, and shared operations/rendering/history where the supported scope requires them. Owner: Phase 2 and relevant editor implementation work. Never advertise missing tools as available.

### P0-06 — Core mutation does not imply visible UI or verified rendering

`SetCrop`, `SetVisual`, `DeleteRange`, and `StitchTrack` exist internally; calls from current editor UI were not found in the inspected editor files. Range removal is available through transcript deletion paths. Existing export tests cover some transformed visual cases but are not evidence of complete manual controls or hardware preview parity.

Required: mark native-only separately; define the intended user-facing scope before tool exposure; add matching manual/review affordances and explicit tests. Owner: Phases 1–2.

### P0-07 — Existing-editor live preview/desktop acceptance closed by user testing

Browser skill connection attempt returned “No browser is available”; prescribed discovery returned `[]`. No substitute browser automation was used. Hardware WebView2 enhancement output, audible playback, actual release navigation, and UI screenshot comparisons were not verified this turn.

Update, October 9, 2026: the user confirmed that the previously listed scenarios
worked as expected in the release build. Close the existing-editor GPU/audio/
desktop gap as user-verified manual acceptance. Exact build/environment and
comparison artifacts were not supplied; no agent-run desktop test is claimed.
See `AI_ACCEPTANCE_RESULTS.md`. Reverify affected scenarios after AI changes;
future AI-specific release checks remain open.

### P0-08 — Large synthetic fixture is not real compressed-recording coverage

The >1 GB fixture is a 1,244,162,538-byte RAW MOV. Its old end-frame-size assertion assumed square Canvas stayed 1280x1280. Explicit rerun reproduced an assertion failure because Canvas now preserves 1280px video with 5% padding in a 1424x1424 output. The test expectation was corrected; export behavior was not changed.

Required: keep explicit synthetic streaming coverage and separately test representative creator H.264/HEVC/AAC recordings, long durations, low-memory systems, and final-frame/audio content. Owner: acceptance.

### P0-09 — No actual OpenRouter integration/model qualification yet

API documentation was reviewed, but no inference request, key storage, or tool-call live probe was performed. No user API key was requested or read. Provider routing/capabilities can differ for the same model ID; free model access is not a production reliability guarantee.

Required: setup, secure credential storage, explicit model probe, route-policy validation, real test IDs/environment evidence. Owner: Phase 3 and release qualification.

## Phase 0 checklist disposition

| Requirement | Status | Evidence / follow-up |
|---|---|---|
| First provider/platform decision | Done | User selected OpenRouter + Windows only |
| Model-selection policy | Done | User-editable model ID; no hardcoded default; actual tested IDs pending Phase 3 |
| Manual editor inventory | Done | `AI_CAPABILITIES.md` with scope and native/UI distinctions |
| Supported/blocked and export evidence | Done for audited existing scope | Automated evidence plus user release-build acceptance; AI capabilities remain unimplemented |
| Existing GPU/audio/desktop gaps | Closed — user-verified | P0-07; release-build confirmation October 9, 2026; agent browser remains unavailable |
| Resource/retention/consent decisions | Specified, not implemented | Setup + privacy specifications; enforce in later phases |

Phase 0 exit: known limitations are documented, current Assistant still says Coming soon, and no unsupported AI tools have been enabled. Phase 1 can start from this inventory. Shipping AI remains blocked until the production plan's release gates pass.

## Next implementation boundary

Phase 1 should introduce native revision/identity and shared mutation coordination first, then batch simulation/publication/history/recovery. Do not attach a model to the existing mutation commands and assume it supplies these guarantees. API-key/model setup comes after the safety foundation.
