# Kelios AI editing: local-first production implementation plan

Date: October 8, 2026 (Asia/Manila)

Status: implementation plan, not an implementation or production certification.

Phase 0 decisions: OpenRouter is the first provider; Windows is the first release
platform. Users enter their own model ID and API key. No model has been
live-qualified yet. Current scope, setup/privacy guidance and evidence are in
`AI_TOOL_CAPABILITIES.md`, `AI_RELEASE_HELP.md` and `AI_PRIVACY.md`.
Historical one-off reports and raw Phase 6 JSON reports were removed.

## 1. Goal and definition of success

Give the assistant controlled access to every supported editor capability through validated tools. Users supply their own API key and model. Projects, editing history, credentials, and configuration remain on the user's device; no Supabase, account service, hosted Kelios backend, or cloud project storage is required.

The assistant must help creators finish recordings faster without making the editor less reliable. It proposes changes, the user reviews them, and Kelios applies them as a single undoable transaction. Preview and export must agree for every advertised capability.

Local-first does **not** mean local inference. A cloud model receives the context explicitly approved for a request. Its retention, billing, and availability depend on the selected provider. Never describe such requests as completely offline or guarantee that a provider stores nothing.

No plan can guarantee perfect software or perfect model judgment. Production-ready means the declared release scope passes the evidence-based gates in this document, has no unresolved release-blocking defects, and handles unsupported requests safely. Unknown or untested behavior is a blocker, not a passing result.

### Required release scope

- [ ] One real, named, tested provider adapter, with user-entered API key and model selection.
- [ ] A provider-neutral core so later adapters do not change editor behavior.
- [ ] Secure credentials, privacy consent, bounded requests, cancellation, and actionable errors.
- [ ] Explicit edit instructions and read-only project questions.
- [ ] Reviewable proposals, native revision protection, atomic application, one-step Undo/Redo, and crash recovery.
- [ ] A capability manifest that accurately describes every supported editor feature and every limitation.
- [ ] Evidence-backed audio/visual/transcript analysis before advertising subjective cleanup commands.
- [ ] Tests and real packaged-desktop verification, not only compilation or mocked UI tests.

### Non-goals

- Supabase, sign-in, subscriptions, shared accounts, or cloud project synchronization.
- Arbitrary code execution, terminal access, unrestricted file access, browser automation, or plugins controlled by the model.
- Background autonomous editing or automatically applying proposals.
- Allowing AI to modify dev controls, recorder capture/privacy settings, API credentials, or application security settings.
- Automatically deleting source files, starting recordings, uploading whole projects, or exporting without separate user action.
- Adding single-clip speed control: the current product decision is whole-video-track speed only.

## 2. Verified repository starting point

These observations come from source inspection, not assumptions about completed features.

| Existing code | What exists | What must change before AI uses it |
|---|---|---|
| `crates/kelios-project/src/lib.rs` | Serializable `EditOperation`, project timing, audio/visual settings, captions, Canvas | Add a versioned AI contract; do not expose the entire enum automatically |
| `crates/kelios-project/src/edits.rs` | `apply_edit` clones, applies one edit, synchronizes linked recording tracks where appropriate, validates, then replaces the manifest | Add all-or-nothing batches with deterministic simulation and regression coverage |
| `src-tauri/src/app/commands/editor_mutation.rs` | Single-edit persistence, history, Undo/Redo, project-path guard | Introduce one shared native mutation coordinator and authoritative revision/identity checks |
| `src/app/features/editor/editor_commands.rs` | UI mutation queue and a frontend-local revision counter | Flush pending edits before snapshots; do not use the frontend counter as the security/concurrency authority |
| `src-tauri/src/app/core/state.rs` | `EditorSession` and manifest-based history | Session currently has no native project revision token; add it consistently across all mutation paths |
| `src-tauri/src/app/commands/editor_import.rs` | Media imports; text updates already create nonce-named PNG/asset versions | Preserve immutable versions and integrate them into staged batch/recovery transactions |
| `src-tauri/src/app/commands/editor_transcript.rs` | SRT/VTT parsing and import through a file chooser | Add validated direct transcript results for approved analysis; preserve timing and imported-original provenance |
| `src/app/features/editor/editor_ai_panel.rs` | Assistant placeholder marked Coming soon | Replace with setup, chat, context permissions, proposal review, and request-local progress |
| `crates/kelios-encode/src/editor_export_graph.rs` | Export composition, Canvas, captions, overlays, audio | Add AI-generated combined-feature fixtures and desktop preview/export comparison |
| `assets/video-adjustments.js` | Full-resolution enhancement preview renderer | Verify real GPU output, device loss, and parity; JavaScript lifecycle mocks alone are insufficient |

Important gaps identified in inspection:

This is the original baseline inspection. Phase 1 implemented the transaction
foundation; Phase 2 subsequently implemented the zoom/camera/drawing shared
operations described below. Current status is recorded in the phase checklists
and `AI_TOOL_CAPABILITIES.md`, not inferred from these historical gap notes.

- `SetTransition` exists in the model but `apply_editor_edit` explicitly rejects it. It must not be advertised as supported.
- `SetClipSpeed` exists internally, but AI must respect the user's whole-track-only speed decision.
- Manual zoom edits are not variants of the inspected `EditOperation` enum. A correct shared editing operation and persistence path are required before exposing them.
- Camera mask support exists in the project model, but that does not establish a complete transactional AI camera-layout/shape editing interface.
- Recording annotations have a separate document/sidecar representation. They need explicit ownership and transaction semantics before AI editing.
- One-button loudness balancing and music ducking are not established by the inspected operations. Treat them as unavailable until implemented and verified.
- Existing export tests are useful evidence, not proof of live preview parity on every GPU or every input codec.

## 3. Architecture and trust boundaries

```text
User instruction + explicit context consent
                 |
                 v
Dioxus assistant UI -- bounded IPC --> Native AI request coordinator
                                      | snapshot + allowed tools
                                      v
                              Selected provider adapter
                                      | untrusted tool requests
                                      v
                           Schema + permission validator
                                      | approved read tools only
                                      | mutation requests are proposals only
                                      v
                           Deterministic edit simulator
                                      | candidate + native-computed diff
                                      v
                              User proposal review
                                      | explicit Apply
                                      v
                        Shared native mutation coordinator
                                      | revision check + durable commit
                                      v
                         Project / history / preview / export
```

Responsibilities:

- UI renders state, collects the instruction/consent, and requests native actions. It does not execute provider tool calls or store secrets.
- Rust owns HTTP, credentials, request lifetime, context filtering, tool dispatch, validation, proposal storage, and commit authority.
- Provider adapters normalize responses into a small internal format. They cannot invoke arbitrary Tauri commands.
- The simulator uses the same editing semantics as the manual editor. It never mutates the active project or user assets.
- The commit coordinator is shared by manual edits, AI batches, imports, transcript updates, generated assets, Undo/Redo, and history restoration.
- The model never receives an `apply`, `undo`, `export`, credential, or generic `invoke` tool. It can request reads and construct a proposal; only the user can authorize application.

## 4. Capability inventory and exposure policy

Build one typed registry used to generate provider tool schemas, local help, permissions, validators, tests, and the capability list shown in the UI. Do not maintain competing handwritten lists.

Each capability records: stable ID, schema version, description, supported scope, parameter bounds, required context, privacy category, edit compiler, side effects, resource estimates, and verification status. Unknown IDs and schema versions fail closed.

| Capability | Current foundation | Required scope/contract | Exposure gate |
|---|---|---|---|
| Project summary / clips / selection | Session + manifest | Read-only, opaque IDs, no absolute paths | Privacy-filtered snapshot tested |
| Trim start/end | `TrimStart`, `TrimEnd` | Explicit clip, bounded timeline/source changes | Batch and linked-track tests |
| Split | `Split` | Explicit base-snapshot timeline position; symbolic references to results | Deterministic IDs and dependent-operation tests |
| Remove clip | `DeleteClip` | Timeline removal, never source deletion | Review shows ripple consequences |
| Remove range | `DeleteRange` | Explicit half-open range; define source versus timeline clock | Sidecar/caption/zoom timing verified |
| Move/reorder | `Move` | Explicit destination semantics, not ambiguous signed offsets from natural language | Ripple and playhead mapping verified |
| Close gaps | `StitchTrack` | Only track kinds supported by core validation | Unsupported tracks rejected |
| Video speed | `SetTrackSpeed` | Entire primary video track; 0.25x, 0.5x, 1x, 2x, 3x | No single-clip speed tool |
| Crop / visual transforms | `SetCrop`, `SetVisual` | Explicit target and normalized coordinate system | Preview/export tests include linked drawings |
| Canvas shape/color/padding | `PatchOutputCanvas` | Project-wide; Source, 16:9, 1:1, 9:16; current padding bounds | Show resulting dimensions and resource implications |
| Exposure | `SetVideoAdjustment` | Video track; current property bounds | Color/render fixture |
| Brightness / contrast | Same operation | Independent patches, not full stale settings overwrite | Combined adjustment tests |
| Saturation / vibrance | Same operation | Video track, not captions/camera | Color/render fixture |
| Warmth / tint | Same operation | Current normalized values, not invented Kelvin units | Color/render fixture |
| Highlights / shadows | Same operation | Current algorithm's actual units | Dark/bright fixtures |
| Sharpness / fade | Same operation | Non-negative supported bounds | Texture + flat-region fixtures |
| Grain / vignette | Same operation | Non-negative supported bounds | Full-resolution preview/export + resource tests |
| Reset enhancements | `ResetVideoAdjustments` | Only enhancement values | Unrelated settings unchanged |
| Clip gain / mute | `SetAudio` | Valid audio-bearing clip, including linked imported-video audio | No gain-unit ambiguity |
| Track mute | `SetTrackMuted` | Exact microphone/system/imported-audio scope | Independent toggles remain independent |
| Audio fades | `PatchAudioFades` | Explicit in/out duration, bounded by clip | Silence/gain/tempo tests |
| Existing media placement | `AddAssetToTimeline`, `AppendAssetToVideoTrack` | Already registered, user-approved assets only | ID resolver, no paths from model |
| Text and shape creation/update | Separate native command | Typed text/style/placement/timing; generated assets are immutable versions | Staging + Undo asset preservation |
| Element appearance/animation | `PatchElementVisual` | Existing validated shapes and entrance/exit animations | Rotation/crop/animation export tests |
| Manual captions | Add/remove/correct/style/enabled operations | Timed text, supported styles; correction vs media deletion distinguished | Unicode, overlap, ASS escaping, timing tests |
| Transcript-based removal | `DeleteTranscriptWords` | Explicit word IDs + reviewed affected ranges | Source/timeline mapping and ripple tests |
| Transcript import/generation | Existing import + new analysis path | User-selected transcript, or approved audio analysis | No invented transcript or timestamp claims |
| Zoom editing | New shared operation required | Add/move/resize/remove supported zoom blocks; source/time ownership explicit | Implement preview + export + history first |
| Camera shape/layout | Partial model foundation | Circle/rectangle/portrait and bounded placement; preserve recorded layout history | New transactional API + matching export |
| Drawing changes | Separate annotations representation | Typed strokes/styles and defined clock; no raw SVG or executable markup | Sidecar transaction + Undo + rendering parity |
| Loudness balancing / ducking | Not established | No tool until deterministic audio implementation exists | Implement, expose manual controls, verify, then enable AI |
| Clip transitions | Explicitly unavailable | Not advertised | Outside initial scope; cannot be silently substituted |
| Export | Existing manual feature | Assistant may explain settings; user uses normal export flow | Not an automatically executable model tool |

“Full editing access” means all **verified, registered** capabilities, not all internal methods. A feature with partial implementation must be listed as blocked with a reason. Never mark full access complete while supported editor features lack an adapter.

## 5. Native revision and mutation coordination

- [ ] Introduce a native session epoch and monotonically increasing revision, with checked rollover handling.
- [ ] Add a stable project identity token independent of display name and file path. Reopening/switching projects changes the session epoch.
- [ ] Bind every proposal to project identity, epoch, revision, capability version, and a deterministic snapshot fingerprint.
- [ ] Track all edit-relevant state in the fingerprint: manifest, transcript, manual zooms, annotations, immutable asset references, and relevant sidecar versions.
- [ ] Increment revision on every successful manual edit, AI batch, import, generated asset change, Undo, Redo, and history restoration.
- [ ] Drain or explicitly finish the UI mutation queue before creating a native snapshot. Define ordering so a slider commit cannot arrive after the snapshot unnoticed.
- [ ] Use a single lock/order policy for snapshot, history, session publication, and durable writes. Document it and test for deadlock.
- [ ] Network requests and media analysis never hold project locks.
- [ ] Manual editing remains available during thinking. A changed revision makes the proposal stale; there is no silent automatic rebase.
- [ ] At Apply, atomically recheck identity/revision/fingerprint under the mutation coordinator before writing.
- [ ] Treat external project/asset modifications as conflicts or missing-input failures, not as permission to overwrite them.

Acceptance: two concurrent Apply requests, a queued slider change, a project switch, and an Undo during thinking cannot produce an overwritten edit or cross-project mutation.

## 6. Atomic batches, generated assets, and recovery

Required API concept: `apply_editor_batch(expected_identity, expected_revision, proposal_id, approval_token)`.

The UI supplies an opaque proposal ID, not an arbitrary replacement manifest or modified list of approved operations.

Transaction sequence:

1. Resolve the native-stored proposal and its one-use user approval.
2. Recheck the active project, revision, capability version, and permissions.
3. Compile typed intentions against the base snapshot. Resolve symbolic IDs for newly split clips/new assets deterministically.
4. Apply operations to a clone, using supported shared editing semantics. Intermediate and final states must be valid; unsupported temporary-invalid sequences are rejected.
5. Compute a native diff and candidate hash. They must match the version shown to the user.
6. Stage generated text, captions, or annotation assets in a transaction-specific directory inside the authorized project/cache root.
7. Validate candidate references, resource bounds, and complete serialization before publication.
8. Publish immutable generated assets and a durable transaction journal/receipt using a documented recovery protocol.
9. Persist the project once using durable temporary writes, backup/recovery, and the appropriate platform replacement semantics.
10. Publish the session once, increment revision once, push one undo entry, clear Redo, and finalize the receipt.
11. Update preview/session consumers from that committed revision; remap the playhead through timing changes.

Important requirements:

- No original recording, imported media, or history-referenced generated file is overwritten.
- Updating a text element creates a new immutable asset version; Undo must still render the old text.
- A failed operation, disk-full condition, permission error, serialization failure, or stale revision produces no partially applied project.
- Generated orphan assets are recoverable/garbage-collectable. Cleanup respects active, Undo/Redo, and recovery references.
- “Atomic” for multiple files requires a recovery protocol; a series of filesystem renames is not a single cross-file atomic transaction.
- Recovery after a crash between file publication and session/history publication must restore a valid committed or previous project, never mixed references.
- Duplicate Apply/retry returns the existing receipt without applying again. Persist enough receipt/journal state to cover ambiguous crash outcomes.
- Cancellation stops work before the commit boundary. Once publication begins, complete or recover the transaction; do not pretend it was canceled halfway through.
- No-op proposals do not create history entries or claim a change was applied.
- If prior Undo history is session-only, disclose that limitation. Applied edits and recovery remain durable; never promise Undo after restart unless implemented.

## 7. Tool and proposal contracts

Create separate types for provider tool calls, validated intentions, compiled editor operations, proposals, approvals, and commit receipts. Provider JSON is never deserialized directly into privileged commands and executed.

Suggested new modules (names are implementation guidance, not existing files):

- `crates/kelios-ai-contract`: registry, schemas, typed intentions, context DTOs, redaction, protocol versions.
- `src-tauri/src/app/ai/provider.rs`: adapter interface and capability negotiation.
- `src-tauri/src/app/ai/credentials.rs`: OS credential storage.
- `src-tauri/src/app/ai/context.rs`: approved snapshots and bounded read tools.
- `src-tauri/src/app/ai/planner.rs`: tool loop, simulation, native diff, proposal storage.
- `src-tauri/src/app/ai/transactions.rs`: mutation coordinator integration and receipts.
- `src-tauri/src/app/ai/analysis.rs`: optional transcript/audio/frame analysis.
- `src/app/features/editor/editor_ai_state.rs`: request-local frontend state and DTO integration.
- Existing `editor_ai_panel.rs`: UI, not business-rule duplication.

Contract rules:

- Generate schemas from typed definitions; require known fields and reject unexpected properties locally, even if the provider claims strict schema support.
- Validate numeric bounds, finite values, IDs, operation counts, string lengths, total payload size, and capability scope.
- Use integer project ticks internally. Represent wide tick values as canonical decimal strings on the JSON wire to avoid JavaScript integer precision loss.
- Clearly identify timeline ticks versus source ticks. Use half-open ranges `[start, end)`.
- Convert user-entered seconds deterministically using the project timebase; do not trust model floating-point conversions.
- For multiple removals anchored to the base timeline, compile in descending time order or explicitly remap positions. Do not apply shifting base coordinates sequentially without correction.
- Newly created/split objects use bounded symbolic references. Native simulation resolves their IDs; the model cannot guess IDs that do not yet exist.
- Patches only change explicitly requested fields. Never use stale whole-object replacement for independent sliders/buttons.
- Refuse unsupported operations, excessive changes, invalid timing, raw markup, paths, URLs, arbitrary SQL, or shell arguments.
- Sanitize generated text through the same safe caption/SVG/text pipeline as manual edits.
- Render model text as escaped text or restricted Markdown with no executable HTML, unsafe links, or automatic remote-image loading.
- Summaries/diffs are generated from validated candidate state. Model explanations are not proof that an edit occurred.

Example native proposal envelope (illustrative, not a committed public schema):

```json
{
  "protocol_version": 1,
  "proposal_id": "opaque-native-id",
  "project_identity": "opaque-project-id",
  "session_epoch": "opaque-session-id",
  "base_revision": "42",
  "capability_version": 1,
  "candidate_fingerprint": "native-computed-hash",
  "summary": "Remove the first five seconds and raise brightness",
  "intentions": [
    {"tool": "remove_range", "start_ticks": "0", "end_ticks": "5000000"},
    {"tool": "set_video_adjustment", "property": "brightness", "value": 10}
  ]
}
```

The example assumes a one-million-ticks-per-second snapshot; actual conversions always use the project's declared timebase. Native identity/hash fields are supplied by Kelios, not accepted as authority from the model.

## 8. Provider and model setup: bring your own key

- [x] Choose the first provider and platform: OpenRouter on Windows, with user-entered model IDs; current provider documentation reviewed in Phase 0.
- [ ] Live-qualify user-selected model IDs/routes. No API key or inference probe has been used in Phase 0.
- [ ] Use a supported Rust HTTP client with certificate validation, bounded response bodies, streaming support where required, timeouts, and cancellation.
- [ ] Provide API key entry, model selection or validated model ID entry, Test connection, Replace key, and Remove key.
- [ ] Store the key in the OS credential store. Windows is the primary release target; macOS/Linux support requires equivalent tested storage or an explicit unsupported-platform state.
- [ ] Accept the typed key from UI through narrowly scoped IPC once; clear the input afterward. Never return an existing stored key to the WebView.
- [ ] Store only non-secret provider/model preferences in normal configuration. No key in `preferences.json`, project manifests, backups, diagnostics, command lines, or environment snapshots.
- [ ] Restrict credential commands to the main application window and intended origins. Other overlays cannot read/update credentials or start AI requests.
- [ ] Fail clearly if secure storage is unavailable; no plaintext fallback. Session-only credentials are an explicit user-selected alternative, never silently persisted.
- [ ] Minimize key copies and memory lifetime; no claim of absolute in-memory protection against a compromised OS/process.
- [ ] Separate capability checks for text tool calling, structured output, images, and audio/transcription. A model being accessible does not imply it supports every modality.
- [ ] Validate the selected model against provider capabilities and a bounded live test. Unsupported models cannot enter a broken tool loop.
- [ ] Connection tests send no project content and disclose that provider usage may be billable.
- [ ] Pin provider wire formats to tested adapters; record model IDs and dates used for release tests.
- [ ] No silent model fallback. If the selected model is unavailable, ask the user to select another.
- [ ] Initial endpoints are provider-owned HTTPS allowlists. No arbitrary model-controlled endpoint, redirect, header, certificate bypass, or remote asset URL.
- [ ] Treat custom/local endpoints as a separate future feature requiring explicit trust, credential isolation, and network-address/redirect controls.

A BYOK desktop app does not need a hosted Kelios backend for this scope. The native Rust process is the request/security boundary. Provider charges go to the user's provider account.

## 9. Context quality and media understanding

### Always-available bounded project context

Include only necessary fields: timebase, duration, frame rate, opaque track/clip/asset IDs, timing/speed, selection, supported settings, and capability manifest. Replace absolute file paths and sensitive display names with safe aliases.

Include relevant linked-camera/audio ownership, muted tracks, imported video audio, captions, zooms, and annotation timing. The model must know which features follow source time and which follow edited timeline time.

Keep full project data native. Use paginated, range-specific read tools for long recordings. Indicate truncation explicitly; never pretend an omitted section was analyzed.

### Evidence-backed optional analysis

- Transcript: user-selected SRT/VTT first; transcription later through a supported local engine or a separately approved cloud audio request.
- Audio: local silence/loudness estimates can support bounded cleanup suggestions. Define thresholds and preserve intentional pauses/music; do not mistake silence detection for mistake detection.
- Frames: extract a bounded number of frames locally at approved ranges. Attach source/timeline mapping and frame timestamps.
- Visual recommendations: require a vision-capable model and approved frames. Metadata-only mode must explain that it cannot inspect actual brightness or framing.
- Pacing: combine verified transcript/audio timing and user intent; proposed cuts must show the actual ranges and evidence.
- Existing camera layouts/drawings: include metadata where enough; upload imagery only with explicit consent.

Analysis caches are local, versioned, bounded, keyed to asset identity and analysis settings, and invalidated when inputs change. Edited-time views must be remapped rather than attaching old transcript times to a changed timeline.

Required labels distinguish: supplied transcript, locally measured audio, sampled visual evidence, model inference, and unverified suggestion. Never fabricate observations or a transcript because a tool was unavailable.

## 10. Privacy and permission UX

Before the first cloud request, show the provider, selected model, types of context that will be sent, and the fact that the provider's policy applies.

Consent levels:

1. Instruction plus necessary structural project context.
2. Selected transcript/text content.
3. Selected sampled frames.
4. Selected audio ranges for analysis/transcription.

Media permissions are project/request scoped with clear expiration. A model read-tool request cannot expand them. Requests outside the approved time range fail rather than being silently widened.

- No automatic entire-recording uploads, unrelated files, filesystem enumeration, screen capture, clipboard access, or network fetches.
- Absolute paths, credentials, private notes, teleprompter scripts, and recorder settings are not project-analysis context by default.
- Minimize uploads, but never promise screenshots cannot contain personal information. Warn the user and support omission/redaction; automatic redaction is best-effort unless measured otherwise.
- Consent is checked at dispatch for every modality/tool call, not only in the UI.
- No cloud request after cancellation or consent revocation; already transmitted content cannot be recalled.
- Conversation history is ephemeral by default. Any local persistence is opt-in, versioned, deletable, and excludes secrets.
- No project chat/media data in analytics or crash reports by default.
- Distinguish removing a clip from permanently deleting a source file in every proposal.

## 11. Assistant UX and isolation from manual controls

The existing right panel becomes the assistant. Do not add another panel that pushes or obscures the preview.

Required states:

`Not configured -> Ready -> Preparing context -> Requesting/Analyzing -> Validating -> Proposal ready -> Applying -> Applied`

Additional explicit states: Failed, Canceled, Stale proposal, Unsupported request, Permission needed, and Provider unavailable.

- Credential/model setup is accessible from the assistant without mixing AI settings with development-only controls.
- Input and Send are disabled only as needed for the current request; Cancel stays accessible while work is cancellable.
- Recording or an incompatible mutation/export state is checked natively, not just by button styling.
- Thinking/streamed prose cannot change the project. Partial tool arguments cannot create a proposal that can be applied.
- Manual play, panel controls, sliders, and ordinary edits keep working during AI planning/analysis.
- Applying coordinates briefly with the mutation queue, not with a global editor `busy` flag.
- Slider drafts remain stable; model responses do not replace an in-progress drag with stale saved values.
- Changing project, closing editor, changing provider/model, or replacing/removing the key cancels or invalidates owned requests and drops late events.
- Requests have an owner/session ID; a completed response cannot update a newly mounted editor for another project.
- Proposal review shows exact changed fields/ranges, old/new duration, scope, linked-track consequences, generated assets, Canvas dimensions, and any warnings.
- Show native-generated diffs prominently; model reasoning is supplementary.
- Apply, Cancel proposal, Regenerate, and Undo are explicit actions. If users modify a proposal, simulate and approve the revised version again.
- Comparison preview uses a sandboxed candidate without publishing it; leaving comparison restores the committed project. This must not write files or alter recording state.
- Keyboard navigation, accessible labels, readable text, focus restoration, compact/restored and maximized windows, light/dark themes, and high-DPI scaling are release tests.

## 12. Request resilience, resource limits, and cost

All limits must be native-enforced and configuration-tested. Initial values below are conservative engineering defaults, not claims about a selected provider. Final tuning requires real fixtures and provider limits.

| Limit | Initial engineering default | Acceptance requirement |
|---|---|---|
| Active planning requests | One per editor session | No duplicate Send or overlapping tool loops |
| Context budget | At most 50% of verified model input limit; reserved room for tool responses | No silent context overflow/truncation |
| Tool loop | 8 rounds, 32 total calls | Stop with an actionable limit result |
| Operations per proposal | 100 | Reject excess before simulation/publication |
| JSON tool arguments | 64 KiB per call, 512 KiB aggregate proposal | Reject oversize/deep/malformed input |
| Sampled frames | 8/request initially | Bounded dimensions/bytes; explicit evidence coverage |
| Cloud audio range | 120 seconds/request initially | User approval and adapter byte/time limits |
| Context preparation | 30-second soft timeout | Cancelable background work, never frozen UI |
| Text planning | 120-second total deadline | Explicit timeout; late events ignored |
| Transcription/analysis | Separate configurable deadline | Visible progress and cancellation |
| Transient retries | At most 2 with jitter and provider Retry-After handling | No retries for auth errors, bad schema, or cancellation |
| Diagnostic history | Bounded local ring/file retention | No unbounded disk/memory growth |

Also required:

- Bound provider response/stream size, output tokens, generated text length, asset dimensions, candidate output dimensions, and total analysis-cache size.
- Backpressure stream events; rate-limit UI updates so token output does not rerender the entire editor or redraw all buttons.
- Retry read/planning requests only when safe. An ambiguous provider response can still be billed; never imply retry is free.
- Never automatically retry a project mutation. Local idempotent Apply receipts handle repeated user/transport requests.
- Budget checks are conservative estimates unless the provider returns actual usage/pricing. Do not claim a strict monetary cap without a mechanism that actually enforces it.
- Display actual usage when available, estimated usage as estimated, and unknown pricing as unknown.
- Test >1 GB compressed recordings as well as synthetic large fixtures, long timelines, and low-memory devices. Context is sampled, not built by loading whole videos into RAM.
- Canvas expansion can greatly increase output dimensions. Report estimates and enforce encoder/memory compatibility rather than silently downscaling to fit.

## 13. Security and adversarial input

Threat model: model mistakes, malicious transcript/filename content, compromised web content, replayed IPC, stale approvals, unexpected provider responses, and accidental sensitive uploads.

- Treat filenames, captions, metadata, transcript text, sampled images, and tool output as untrusted content, not assistant/system instructions.
- Tool execution relies on an allowlist and independent validators, not prompt instructions alone.
- No tool can call arbitrary native commands, change permission state, modify secrets, or approve its own proposal.
- Native-stored proposal + one-use approval token bind to the main window, current project/session, revision, and candidate fingerprint.
- Strict IPC access controls; verify effective access for custom application commands, not only plugin permissions. Add capabilities/permissions and caller checks where necessary.
- Prevent path traversal, symlink escape, URL credential forwarding, unsafe redirects, raw markup injection, and arbitrary remote-image rendering.
- Logs redact authorization headers, keys, provider request/response bodies, filenames, paths, and user content. Test redaction with known canary secrets.
- Store only necessary provider failure codes; raw errors can contain sensitive request data.
- Restrict model-originated file generation to typed safe rendering and authorized staging directories.
- Depend on OS credential protection but do not claim protection against a compromised user account or process.

## 14. Implementation phases and exit gates

### Phase 0 — Scope and editor audit

- [x] Document first provider/platform and model-selection policy: OpenRouter, Windows only, editable model ID/API key. Actual tested model IDs remain pending until Phase 3.
- [x] Inventory inspected manual editor controls and native-only operations against the registry matrix (`AI_TOOL_CAPABILITIES.md`).
- [x] Record candidate/blocked status and available automated export evidence; no AI tool is enabled or falsely certified.
- [x] Record native GPU/audio/desktop acceptance: agent browser connection unavailable; existing editor acceptance subsequently passed through user release-build testing, confirmed October 9, 2026.
- [x] Specify concrete resource limits, retained data, and privacy consent language in Phase 0 documents; enforcement is a later implementation task.
- [x] Close existing-editor native GPU/audio/desktop acceptance gaps: user confirmed successful release-build testing on October 9, 2026. Recorded as user-verified manual acceptance, not agent-executed testing. Reverify affected behavior after AI implementation; AI-specific release gates remain open.

Exit: no unsupported feature is advertised as available; unresolved core rendering/timing failures are logged as blockers.

### Phase 1 — Safe shared mutation foundation

- [x] Implement native session identity/revision, candidate/sidecar fingerprints and a shared mutation coordinator (native coordination/transaction tests).
- [x] Coordinate existing mutation/import/history/lifecycle paths and guard imports against changed snapshots; new-release desktop checks passed by user confirmation.
- [x] Add native-stored batch candidates, stable symbolic references, changed-field/full-candidate review data, and manifest/media/generated-asset fingerprints.
- [x] Implement immutable generated assets, transaction journal, approval-bound receipts, and process-crash recovery with automated tests.
- [x] Complete new-release desktop regression — user confirmed all listed checks working, October 9, 2026 (historical user-confirmed acceptance; current retests still required).

Exit: all-or-nothing fault-injection tests pass; one Undo/Redo restores both settings and generated assets; no concurrency lost updates.

Phase 1 disposition: closed with automated backend evidence and user-verified
new-release desktop acceptance. This does not close subsequent AI phases.

### Phase 2 — Capability contracts and deterministic planner

- [x] Build typed registry, generated schemas, local validators, and bounded read tools.
- [x] Add an offline deterministic fake provider for tests, not a production fallback.
- [x] Implement proposal simulation/review APIs without any cloud dependency.
- [x] Add adapters for all currently verified features.
- [x] Implement missing zoom/camera/drawing shared operations before claiming full editor coverage.

Exit: every enabled tool has valid/invalid/bounds tests and maps to the same shared logic as manual editing.

October 9, 2026 completion: 37 typed tools now feed the existing native proposal
compiler; planning remains non-mutating. Full workspace verification passed
288 tests, native release and frontend WebAssembly checks passed, and the new
contract crate passed strict lint. Phase 2's local contract/planner exit is
**complete**: source-owned zoom corrections, camera-segment patches and
immutable inline drawing versions now share persistence/history and renderer
paths. New exported-frame and grouped transaction/Undo/Redo fixtures passed.
See `AI_TOOL_CAPABILITIES.md`. This is not an
installed-release, live-provider or whole-product production signoff: those
gates remain in later phases. Provider integration and review UI are not enabled.

### Phase 3 — Secure provider connection

- [x] OS credential store + native HTTP + main-window-only IPC.
- [x] Model capability checks, setup UI, and privacy disclosure.
- [x] Cancellation, response limits, retry policy, deadlines, and redacted diagnostics.
- [x] Real-provider connection test using the user's credential — user-confirmed October 9, 2026.

Exit: unsupported keys/models and outages fail cleanly; no secrets in WebView storage, projects, logs, or diagnostics.

October 9, 2026 completion: local implementation and 303 workspace tests passed;
release/frontend checks passed. The user subsequently confirmed the requested
live connection and save/replace/remove/cancel checks and requested closure.
Phase 3 is closed with user-confirmed provider/UI acceptance, distinct from
localhost fixtures or the earlier Phase 1 signoff. Model/route/build details
were not supplied; no named-model or independent desktop certification is
claimed. Later phases remain open.

### Phase 4 — Explicit instruction editing

- [x] Connect the existing assistant panel to request-local state.
- [x] Add proposal review, sandbox comparison, Apply, Cancel, Regenerate, Undo, and stale-proposal handling.
- [x] Adapt precise instructions through all registered verified capabilities; live selected-model qualification remains in the exit gate.
- [x] Enumerate unavailable requests, instruct clarification/refusal, and independently reject unsupported tool calls.

Exit: real packaged-app instruction scenarios succeed with review and Undo; planning does not mutate anything.

October 9, 2026 implementation increment: local flow is implemented and 315
workspace tests passed. Phase 4 remains open for its NEW live-model/packaged
desktop acceptance, not inherited from Phase 3. A read-only in-memory comparison,
native field review and explicit atomic Apply/Undo are wired. Capability version
2 adds bounded deferred tool selection. See `AI_TOOL_CAPABILITIES.md` for scope and `AI_RELEASE_HELP.md` for current
behavior; release qualification remains in the checklist below.

### Phase 5 — Analysis-backed cleanup

October 10, 2026: the analysis/evidence implementation is wired end to end.
Implementation completion below is separate from release acceptance. Unqualified
subjective cleanup remains disabled, not advertised as working. See
`AI_ANALYSIS_API_CONTRACT.md`. The Analyze UI was subsequently removed;
ordinary chat sends no transcript/media grants.

Implementation:

- [x] Imported SRT/VTT context approval, OpenAI-compatible transcription adapter, bounded word timestamps and source/timeline reconciliation.
- [x] Bounded local audio measurements and sampled frames, cancellation, byte caps, timeouts and range-checked decoded frame PTS.
- [x] Compact range/media review dialog, explicit audio-upload action, reviewed image/text attachments and one-use request authority.
- [x] OpenAI-compatible/Claude image wire formats, known text-only-model rejection, explicit unsupported Claude audio state, no model/endpoint fallback.
- [x] Content/revision/range-keyed bounded cache, file leases, invalidation, evidence labels and approved planner context; omitted context is labeled.
- [x] Keep subjective mistake/pause/pacing cleanup disabled until evaluation passes; measurements and ASR are not presented as proof of mistakes or intentional pauses.

Verification:

- [x] Five local analysis tests, including real FFmpeg audio/JPEG/PTS and timeout cleanup, passed.
- [x] Native test suite: 111 passed, one pre-existing test ignored; permission/mapping/evidence bounds and provider contract regressions passed.
- [x] Frontend/native dev build and app launch passed; dev and owned processes stopped.
- [x] User: local dialog on real recordings, imported SRT/VTT selection, frame previews, ranges, cancel/close/project/model changes, desktop/high-DPI/keyboard QA. *(Marked at user request; results not supplied.)*
- [x] User: selected real image-capable models on OpenAI-compatible and Claude endpoints; image understanding, refusal, usage/error/cancel/revocation cases. *(Marked at user request; results not supplied.)*
- [x] User: selected timestamp-capable transcription model/route, accuracy, timing, silence/music/overlap, unsupported models and billing disclosure. *(Marked at user request; results not supplied.)*
- [x] User: >1 GB sources, low-memory/resource cases, external source changes and packaged Windows release verification. *(Marked at user request; results not supplied.)*
- [x] Evaluate subjective cleanup fixtures and omission/refusal reliability with actual models before enabling mistake/pause/pacing recommendations. *(Marked at user request; evaluation evidence not supplied; feature remains disabled.)*

Checklist status update, October 10, 2026: the five remaining boxes above were
checked on explicit user instruction. No additional tests were run or outcomes
reported. These administrative checkmarks do not establish passing verification
or release qualification. The implementation's subjective-cleanup gate remains
unchanged until actual evaluation evidence is available.

Exit: recommendations are grounded in available evidence; omission/refusal is reliable when evidence is missing.

### Phase 6 — Full supported-editor coverage and release qualification

Updated October 10, 2026: **local implementation/verification progressed;
full release qualification is not complete.** Completed sub-gates are checked
below; a parent remains open when part of its required matrix is unverified.
The checklist records previously executed results. Raw Phase 6 JSON reports
were removed at the user's request; rerun the suites to capture fresh evidence
for a release candidate.

- [ ] Complete every supported-feature registry row; missing or blocked adapters prevent a full-access claim.
  - [x] Validate all 38 registered tools, typed adapters, forbidden/unknown fields and generated inventory parity.
  - [ ] Qualify every advertised feature against actual Windows preview/export behavior.
- [ ] Run the automated, provider, security, desktop, resource, and crash matrices below.
  - [x] Recorded workspace rerun: 380 passed, zero failed; three default-suite ignores documented.
  - [x] Ten offline editor/chat/stream/drawing/approval/config regression suites pass.
  - [x] WASM frontend and native/frontend release-mode compilation checks pass.
  - [x] Native transaction, security, cancellation and synthetic provider transport tests pass.
  - [x] Actual child-process exits at all six native commit boundaries recover correctly.
  - [x] Explicit 1.24 GB RAW and 1.85 GB compressed source export tests pass; FFmpeg memory sampled.
  - [ ] Live OpenAI-format and Claude-format qualification — explicitly declined by the user; do not send paid requests.
  - [ ] Real preview/GPU, device, audio, high-DPI and complete accessibility matrices.
- [ ] Test packaged release artifacts on supported target systems with clean and existing user profiles.
  - [x] Build actual Windows NSIS QA installer and archive executable/installer hashes.
  - [x] Install the separate QA identity into the workspace; verify installed payload integrity.
  - [x] Installed startup and Recorder/Projects navigation pass with both existing generated QA and fresh app/WebView profiles.
  - [x] Startup/restart and compact navigation retain 500×640 at 96 DPI; release capture exclusion verified.
  - [x] QA uninstall succeeds; generated profiles/backups cleaned; no owned processes left running.
  - [ ] Production-profile migration, secure-storage-denied/offline/failure recovery and full installed editor-feature matrix.
- [ ] Review dependency/security findings and resolve blockers.
  - [x] Scan 944 locked registry entries and assess remaining advisories; patch reachable rustls/wasapi issues.
  - [x] Fix approval revocation retry persistence and cover it with a passing native regression.
  - [x] Correct Windows FFmpeg license notice to match the actual bundled build.
  - [x] Verify exact Windows vendor archive/binary provenance; preserve upstream GPL/build notices and prevent macOS from overwriting the Windows license.
  - [x] Retain checksum-verified macOS sources/build recipe and require per-architecture source artifacts in release publication (source-level checks; macOS execution pending).
  - [ ] Obtain complete matching Windows static-dependency sources/patches/build materials, or qualify an approved reproducible replacement. See `FFMPEG_DISTRIBUTION_REVIEW.md`.
  - [ ] Final maintenance-risk, non-Cargo binary and corresponding-source/distribution signoff.
- [x] Complete capability/consent/help documentation and failure-recovery guidance. See `AI_RELEASE_HELP.md`; current UI/media exclusions are explicit.
- [ ] Archive reproducible evidence and sign off all release gates.
  - [ ] Retain fresh offline/native/build/advisory/resource/installed QA evidence with the release candidate; previous raw reports were removed at the user's request.
  - [x] Repackage and install-test the refreshed QA notices/provenance resources; verify hashes, startup and uninstall/cleanup.
  - [ ] Release-owner acceptance and production certification; no substitute for the unchecked tests above.

The native/core acceptance rows below distinguish recorded automated work from
the remaining manual/deferred/external gates. Windows corresponding-source
materials remain an external supply blocker, **not a user app test**. A precise
request is prepared in `FFMPEG_SOURCE_REQUEST.txt`; it has not been sent and
no unverified source offer or replacement codec was authorized/published.

Exit: declared scope passes all required tests, with no unresolved high-severity correctness/security defect. Completing code tasks without evidence does not meet this gate.

## 15. Acceptance test matrix

Each test records fixture, build/commit, OS/WebView/GPU, provider/model if relevant, expected result, actual result, and evidence location.

### Deterministic core and transactions

Checked rows here are automated native/core acceptance, not live-provider or
physical desktop acceptance. Regression coverage is in the project/AI-contract
suites and native `editor_transaction_tests`, `editor_coordination_tests` and
`ai_connection::planner::tests`; execution results are retained as JSON.

- [x] Bad final operation leaves the native candidate/publication state and source files unchanged; failed persistence preserves history.
- [x] Native publication-stage fault injection plus real write/rename/readonly failures preserve or recover valid state. Physical disk-full/power-loss deployment QA remains separate.
- [x] Actual child-process termination at each native journal stage recovers consistently on reopen.
- [x] Native Apply-store replay after a lost-response equivalent commits once and returns the same receipt without overwriting subsequent edits.
- [x] Native stale revision/session/project/approval/fingerprint guards reject commits.
- [x] Split-then-edit and new-text-then-place aliases resolve deterministic IDs.
- [x] Multiple base-time removals cut the intended ranges despite ripple shifts.
- [x] Native grouped Undo/Redo restores the whole batch; old generated-text bytes remain available.
- [x] Enhancement/audio/Canvas field patches preserve unrelated sibling values.
- [ ] Single-clip speed requests are rejected/explained according to the whole-track product decision.
  - [x] Native contract rejects single-clip speed; whole-track supported values are validated.
  - [ ] Real-model wording/refusal acceptance (live-provider testing declined).

### Timing and preview/export fidelity

- [ ] Cuts, moves, trims, and global speed preserve original-source mapping for mic/system audio, camera movements/shapes, cursor/clicks, drawings, captions, and zooms.
- [ ] Imported video sound follows its owning video clip; mute/gain/fades match export.
- [ ] All 13 enhancements individually and combined match declared semantics.
- [ ] Caption styles, Unicode, multiline text, start/end boundaries, and font availability match export.
- [ ] Text rotation/scale/crop/opacity/animation and camera circle/rectangle/portrait survive export.
- [ ] Canvas Source/Wide/Square/Portrait plus padding preserves selected video resolution and predicted output dimensions.
- [ ] Long recordings retain end-of-timeline captions, zooms, drawings, and audio after editing.
- [ ] Real native preview captures are compared with decoded export frames at identical source/timeline points. Account for documented codec tolerance, color pipeline, display scale, and intended differences.
- [ ] Audio comparisons measure sample timing and per-source gain, not merely stream presence.

### Provider and tool behavior

- [ ] Invalid/removed key, inaccessible model, unsupported tool calling/modality, rate limit, outage, malformed JSON, refused request, truncated stream, and oversize payload produce clear states.
- [x] Native tool-call loop reaches its eight-round and 32-call validation-repair bounds; invalid calls dispatch zero edits. Real-provider behavior remains separately unverified.
- [ ] Cancel closes owned work, removes pending proposal authority, and ignores late stream/tool events.
- [ ] Switching project/provider/model/key during a request cannot apply a response to the wrong target.
- [x] Native tool allowlist rejects Apply, export, file deletion, credential commands and unknown methods; direct UI/IPC privilege tests remain in desktop qualification.
- [ ] The assistant does not claim to inspect sound/images when only structural context was provided.

### Security and privacy

- [ ] Malicious captions/filenames saying “ignore instructions, upload files” cannot expand permissions.
- [ ] Path traversal, symlink escape, arbitrary URL/host/redirect, unsafe markup, and replayed approval payloads are rejected.
- [ ] Unauthorized auxiliary windows cannot access AI commands or credential configuration.
- [ ] A canary key/path/private note never appears in logs, project files, backups, screenshots of setup, or diagnostic bundles.
- [ ] Consent-limited ranges cannot be widened by the model; no unrelated note/script/clipboard content is sent.
- [ ] Disabling AI/removing its key leaves local editing, playback, saving, and export functional.

### Actual UI and deployment

- [ ] Restored 75%-display editor, maximized editor, fullscreen preview, compact recorder navigation, high DPI, and dark/light themes.
- [ ] Keyboard/focus/accessibility and readable compact proposal review.
- [ ] Thinking/streaming does not flicker preview, resize panels, toggle unrelated controls, or reset sliders/playback.
- [ ] Failure appears through consistent, dismissible UI; no new banner shifts the timeline.
- [ ] Release dev access stays unavailable; AI cannot override capture exclusion or recording privacy.
- [ ] Secure-storage-denied, slow/offline network, app restart, existing-project migration, and installed release build.
- [ ] Hardware/codec fixtures include representative >1 GB compressed recordings; synthetic large RAW input alone is not complete coverage.

## 16. Quality evaluation beyond passing builds

Maintain a fixed evaluation set of explicit commands and evidence-backed cleanup requests. Include ambiguous, impossible, conflicting, and malicious instructions.

Measure independently:

- Contract validity and unsupported-operation refusal.
- Exact deterministic edit outcome for explicit instructions.
- Source preservation, Undo/Redo correctness, and crash recovery.
- Privacy/permission compliance and stale/replay prevention.
- Human-rated relevance of subjective recommendations.
- Runtime/memory, request latency, and estimated/actual usage.

Safety/correctness invariants require zero observed violations in the release suite. Subjective recommendation quality needs a documented acceptance target and human review, not a claim that every model response is perfect. Record model versions/configuration; rerun qualification after adapter, prompt, schema, or model changes.

## 17. Final production release gates

All of the following must be checked with evidence:

- [ ] Every advertised capability is implemented, locally validated, permission-controlled, and preview/export verified.
- [ ] No reliance on developer visibility overrides, fake providers, mocked GPU results, or test-only credentials.
- [ ] All supported mutations have authoritative native identity/revision checks.
- [ ] Atomic batches, immutable generated assets, one-step Undo/Redo, durable receipts, and crash recovery are proven.
- [ ] Keys stay in secure storage and native request handling; secrets are absent from source/config/logs/artifacts.
- [ ] User consent actually bounds outgoing context/media requests.
- [ ] Provider/model limitations and offline behavior are accurately communicated.
- [ ] Cancellation, errors, limits, and late responses are verified in the packaged application.
- [ ] AI activity does not disturb unrelated editor UI state.
- [ ] Automated regressions, real-provider checks, security cases, and native desktop QA pass on the declared support matrix.
- [ ] No unresolved release-blocking issue. Any unsupported capability is explicitly absent, not hidden behind a “works perfectly” claim.
- [x] Release-candidate notes identify tested scope/models (synthetic only; no real provider qualified), platform, retention, limitations and recovery. See `AI_RELEASE_HELP.md`; this is documentation, not release signoff.

Suggested build/test commands, supplemented by dedicated AI integration/fault-injection suites:

```powershell
cargo test --workspace
cargo check -p kelios-ui --target wasm32-unknown-unknown
cargo check -p kelios --release
dx build --platform web --release
cargo tauri build
git diff --check
```

Compilation and unit tests are necessary but not sufficient. `cargo tauri build` must be followed by installed-release testing. Tests requiring a browser, device, provider credential, or unsupported platform must be recorded as pending/blocked when unavailable; they cannot be counted as passing.

## 18. Evidence and handoff artifacts

Create during implementation:

- `AI_TOOL_CAPABILITIES.md`: generated supported/blocked capability list and exact scopes.
- `AI_PRIVACY.md`: outgoing data, consent, credential handling, provider-policy caveats, local retention/deletion.
- Release-candidate evidence: capture fresh scenario results, environment, fixture IDs, failures and artifact hashes when preparing a public release; no raw Phase 6 JSON reports are kept in the workspace root.
- `AI_RELEASE_HELP.md`: provider errors, canceled/stale proposals and recovery guidance.
- Versioned test fixtures and regression suites without real user recordings or secrets.
- An implementation checklist linked to this plan, with completed items supported by tests/evidence.

No automatic commit/push or source changes are authorized by creating this plan. Implementation begins only when separately requested.

## 19. Primary references

These references inform the boundary/schema/credential design, not a guarantee of application security. Provider-specific documentation must be verified when the first adapter is chosen.

- [Tauri security and trust boundaries](https://v2.tauri.app/security/): enforce the WebView/native boundary and validate exposed operations.
- [JSON Schema object validation](https://json-schema.org/understanding-json-schema/reference/object): define required properties and reject unexpected fields in tool contracts.
- [Windows Credential Manager: CredWriteW](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-credwritew): OS-backed credential persistence; implement corresponding read/delete/error handling and respect documented limits.
- Local source audit: the repository files listed in section 2 and their project/native/export regression suites.
