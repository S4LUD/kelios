# AI acceptance evidence ledger

Date: October 8, 2026 (Asia/Manila)

Stage: Phase 0. **AI implementation/provider/model certification: not performed.**

Baseline: application commit `49c445e`, plus Phase 0 documentation and a test-only Canvas assertion correction. Windows 11 Pro 10.0.26300 is the current test host. Do not generalize this to all supported Windows/GPU/codec combinations.

## Current-turn verification

| Check | Result | Evidence / limits |
|---|---|---|
| `cargo test --workspace` | PASS | Exit 0; 240 tests passed; one explicitly ignored resource test; includes native/UI/model/export suites |
| `cargo test --workspace --quiet` | PASS before and after resource-test correction | Same 240 passing tests; one ignored resource fixture; no provider access |
| Explicit >1 GB fixture before expectation correction | FAIL, test expectation stale | Decoded end frame was 6,083,328 bytes versus old 4,915,200-byte expectation; new Canvas policy requires 1424x1424 rather than 1280x1280 |
| Explicit >1 GB fixture after correction | PASS | `cargo test -p kelios-encode streams_a_gigabyte_source -- --ignored --nocapture --test-threads=1`; one test passed; streamed 1,244,162,538 source bytes with combined effects |
| `cargo check -p kelios --release` | PASS | Exit 0; native optimized-profile compilation, not installed-release runtime QA |
| `cargo check -p kelios-ui --target wasm32-unknown-unknown` | PASS | Exit 0; frontend compilation, not GPU/browser verification |
| `git diff --check` | PASS | No whitespace errors; normal Windows line-ending warnings only |
| Browser skill live verification | UNAVAILABLE | Complete skill read; default connection failed; recovery-guidance discovery returned `[]` |
| OpenRouter documentation review | DONE | Tool calling, model metadata, privacy/routing, key validation; links in setup/privacy docs |
| OpenRouter live key/inference test | NOT RUN | No key supplied/read, no model ID chosen; belongs to Phase 3 |

The fixture correction changes test assertions only: require probe dimensions 1424x1424 and a corresponding decoded RGB frame length. It does not alter export/render behavior or relax the original preservation/audio assertions.

## Automated export evidence included in the workspace suite

- Canvas dimensions/padding bounds and nine real pixel comparisons preserving source geometry/detail.
- Caption rendering and escaping, element animation/rotation/crop/anchor, circle/legacy camera output, recorded camera movement/all three shapes.
- Drawings follow clip visual transforms across cuts; cursor order/size follows source resolution.
- Imported video audio timing after speed change, audible late content, mono/stereo gain parity, non-normalized summing, >100% gain.
- Ten-minute H.264/AAC timeline exported at 2x with end-caption/audio checks.
- All enhancement controls change actual FFmpeg pixels and share the expected LUT; flat sharpness behavior and enhancement persistence after edits.

These tests validate selected deterministic/export behavior. They are not a live browser GPU comparison, human listening test, or an AI-provider evaluation.

## User release-build acceptance — confirmed October 9, 2026

The user reported testing the previously listed native preview/export, audio,
desktop navigation/layout, and long/large-video scenarios successfully, then
explicitly confirmed these tests used the release build. The existing-editor
GPU/audio/desktop gap is closed as **PASS — user-verified manual acceptance**.

The exact tested release version/commit, GPU/driver/WebView2 versions, fixture
identities, and screenshots/measurements were not supplied. Do not substitute
the agent's test-host details or baseline commit for the user's tested build.
This is accepted user-reported evidence, not independently reproduced automation
or certification of every codec/device. Actual test dates were not supplied;
October 9 is the confirmation date.

Re-test affected scenarios after AI changes. This signoff does not cover future
AI Apply/Undo, concurrency, cancellation, permissions, or model behavior.

## Production gate disposition

| Gate | Status | Required evidence |
|---|---|---|
| Native project revision/epoch/stale protection | BACKEND VERIFIED | Native tokens, mandatory proposal guards, SHA-256 manifest/assets/sidecar fingerprints, external-source change tests |
| Shared coordinator across existing mutation/import/history paths | VERIFIED FOR PHASE 1 | Automated coordination tests plus user-verified new-release desktop checks; no provider integration yet |
| Atomic multi-operation Apply / single Undo | BACKEND VERIFIED; REVIEW UI LATER | Native-owned candidates and approval-bound APIs; text-version Undo/Redo and batch rollback tests; no model can execute Apply |
| Journal/immutable asset publication/crash recovery | BACKEND VERIFIED | Actual subprocess termination at six boundaries, synced atomic manifest replacement, checksummed receipts, safe staging and source preservation |
| Phase 1 new-release desktop regression | PASS — USER-VERIFIED | User confirmed all listed checks working October 9, 2026; see checked-off release checklist |
| Runtime capability registry | NOT IMPLEMENTED | Generated schemas/inventory, every tool validator and permission test |
| OpenRouter setup and Windows credential store | NOT IMPLEMENTED | Installed app configuration/key replacement/removal/permission tests |
| User-entered model qualification | NOT RUN | Named IDs, actual inference routes, tool and modality probes |
| Privacy/limits enforcement | SPECIFIED ONLY | Dispatch-level consent, resource limits, redaction canaries |
| Existing-editor GPU preview/export behavior | PASS — USER-VERIFIED | User confirmed listed scenarios working in release; environment/artifacts not supplied |
| Existing-editor audible desktop audio behavior | PASS — USER-VERIFIED | Same release-build confirmation; no agent listening/measurements claimed |
| Existing-editor long/large-recording scenarios | PASS — USER-VERIFIED | Covered by user's confirmation of listed tests; no codec/fixture details supplied |
| AI installed-release smoke/UX/accessibility | OPEN | Future AI Apply/Undo, late responses, cancellation, permissions, and accessibility must be tested after implementation |
| Local editor tool adapter coverage | PASS — AUTOMATED | 37 registered tools; direct-edit/manual-core fixtures and compiler/overlay export tests. Deferred capabilities remain blocked; live AI/UI qualification is still open |

## Evidence protocol for later phases

Phase 4 implementation increment, October 9, 2026: native tool loop, request-
scoped structural/transcript consent, sandbox simulation, native paginated
review and comparison/Apply/Cancel/Regenerate/Undo UI implemented. Full workspace
rerun passed 315 tests with 2 ignored entries. Initial parallel export failures
revealed clock-based workspace collisions; atomic temporary reservation plus
32-workspace isolation regression fixed them, and encode/full reruns passed.
No real model/desktop editing acceptance has been run. Browser recovery again
returned no connected browser. Phase 4 remains OPEN for its specific release/
live-model exit; see `AI_PHASE_4_PROGRESS.md`.

Phase 4 packaged build: `cargo tauri build` passed after the above regression
fixes. Release frontend, executable and both MSI/NSIS installers completed.
Executable size 66,802,176 bytes; MSI 344,621,056 bytes; NSIS 313,040,869 bytes.
This is new build evidence only, not installed-desktop or real editing-model
verification. Do not reuse the Phase 1/3 acceptance as this new UI's signoff.

Phase 3 acceptance update, October 9, 2026: the user answered “yes close it”
after being asked to confirm live OpenRouter connection and save/replace/remove/
cancel testing. The remaining Phase 3 provider/UI gates are closed as
PASS — USER-CONFIRMED ACCEPTANCE. Exact model/route/build and detailed restart/
negative-case evidence were not supplied; no agent-run live test or named-model
certification is asserted. This supersedes the OPEN status in the earlier
Phase 3 increment below. Later editing/analysis/release gates remain open.

Phase 3 increment, October 9, 2026: 303 workspace tests passed, native release
and frontend checks passed. New evidence includes an actual Windows Credential
Manager round trip on a unique synthetic target and localhost HTTP two-round,
redirect, size/cancellation fixtures. Fifteen Phase 3 tests passed. Secure setup
is available in the Assistant panel, but no actual OpenRouter model/key/route
or new installed UI was tested. Phase 3 live-provider/release acceptance remains
OPEN; see `AI_PHASE_3_PROGRESS.md`. Browser discovery returned no connection.

Phase 2 local contract increment, October 9, 2026: 30 generated/typed tools,
bounded redacted reads and native proposal adapters implemented. Full workspace
tests passed 276 cases (2 ignored entries), native release and WebAssembly checks
passed, and strict new-contract-crate lint passed. Phase 2 remains open for
manual zoom/camera/drawing shared operations and full parity qualification.
No Phase 2 installed-release or provider acceptance is claimed. See
`AI_PHASE_2_PROGRESS.md` for exact tested and outstanding scope.

Phase 2 completion update, October 9, 2026: the previously open shared zoom,
camera and drawing operations now exist, with 37 registered tools. Workspace
tests passed 288 cases (2 ignored entries), release/frontend checks and strict
contract-crate lint passed. New tests cover original-source ownership through
cuts/speed/reordering, mask/placement isolation, drawing-version export/reset,
schema migration, invalid-input rollback, atomic commit and grouped Undo/Redo.
Phase 2's local contract/planner exit is complete. New installed-desktop GPU,
provider and assistant UI acceptance remain later-phase gates; no production
AI release or new installer acceptance is asserted.

Phase 1 manual acceptance update, October 9, 2026: after receiving the new
release/checklist, the user reported everything working and requested checking
off the remaining items. All Phase 1 desktop checklist items are accepted as
user-verified. Exact hardware/fixture details and independent captures were not
supplied. Phase 1 is closed; later AI provider/tool/UI gates remain open.

Phase 1 foundation update, October 9, 2026: 246 workspace tests passed (one
explicit resource test ignored), native release compilation and frontend
WebAssembly checks passed. New coverage includes batch rollback/equivalence,
native revisions, concurrent independent writers, and injected persistence
failure/grouped history/no-op behavior.

Phase 1 completion increment, October 9, 2026: 263 workspace tests passed,
WebAssembly/native release compilation passed. New coverage includes journal
publication/recovery, approval-bound/checksummed receipts, generated-byte
fingerprints, combined-cache binding, text asset version preservation,
cancellation, actual Windows permission failures, and six subprocess crash
boundaries. The ignored child helper is executed by its passing parent crash
test; the large export resource test is separately invoked when requested.
Disk-full faults are injected; no user drive was deliberately filled. Browser
verification discovery again returned no available browser. See
`AI_PHASE_1_PROGRESS.md` and the new-release checklist for the one remaining
manual acceptance gate. This is not a new installed-desktop signoff.

Packaged release build: `cargo tauri build` completed successfully after the
Phase 1 implementation. Its `dx bundle --release` frontend build also passed.
Artifacts:

- `target/release/kelios.exe`
- `target/release/bundle/nsis/kelios_0.1.0_x64-setup.exe` (308,593,158 bytes)
- `target/release/bundle/msi/kelios_0.1.0_x64_en-US.msi` (339,714,048 bytes)

NSIS SHA-256: `8BE7C7B897898657BF169B22347608E7AA911D641A6ECD5065849F278A88091F`.

These are build results, not installation/runtime results. The browser-testing
skill's connection/recovery discovery returned no available browser. The new
manual gate remains open; use `AI_PHASE_1_RELEASE_CHECKLIST.md`.

Lint evidence: `cargo clippy -p kelios --all-targets --no-deps` completed with
warnings (style/API argument-count and a Windows-only test permissions warning).
Strict dependency-inclusive `-D warnings` stopped on existing project-crate
`collapsible_if` and `chunks_exact_to_as_chunks` warnings. Neither command is
reported as a warning-free lint pass; cleanup remains a release-maintenance
item, separate from the passing transaction correctness tests.

For each acceptance scenario record:

1. Scenario ID, declared capability/permission scope, and fixture identifier.
2. Application commit/build mode, Windows version, WebView2 version, GPU/driver where relevant.
3. Entered model ID, actual route, routing/privacy parameters, and test date for provider cases.
4. Expected project/audio/frame outcome and actual outcome.
5. Sanitized evidence location, pass/fail/pending, and blocking issue identifier.

Do not record API keys, raw provider bodies, private user recordings, or sensitive paths. New model/adapter/schema changes invalidate affected qualification results. “Not run” and “unavailable” never count as passing.
