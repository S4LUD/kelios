# Kelios — Free / Pro feature enforcement plan

Created: 2026-10-13 (Asia/Manila)

Status: **Core enforcement and expansion implementation complete in source. Automated expansion tests and Windows/WASM compilation passed. Newly added screens still need installed-app/user qualification; earlier Phase 5 confirmation is not reused as evidence for new code.**

This preserves the final Free / Pro recommendation from the 2026-10-12 conversation, recovered from conversation history on 2026-10-13. The owner approved implementation on 2026-10-13, confirmed Free 720p, the styling split and explicit Pro grants for existing valid keys, and rejected legacy receipt fallbacks. Pricing remains separate and unapproved.

The existing license-management system is separate from feature enforcement. Activation, expiry, device limits, signed offline verification, revocation and device restoration exist. Explicit signed entitlements now authorize the native paid-feature boundaries; an empty entitlement list never implies Pro.

## 1. Feature matrix

| Feature                                   | Free                                 | Pro                                  |
| ----------------------------------------- | ------------------------------------ | ------------------------------------ |
| Screen/window recording, camera and audio | Included                             | Included                             |
| Recording duration, count and FPS         | No artificial limits; hardware-based | Same                                 |
| Original recording quality                | Preserved                            | Preserved                            |
| Basic cuts, trimming and speed changes    | Included                             | Included                             |
| Export                                    | Standard, up to 720p                 | Standard, High and Source resolution |
| Watermark                                 | None                                 | None                                 |
| Smart Zoom and drag-aware framing         | Preview only                         | Apply and export                     |
| Cursor and camera styling                 | Basic defaults                       | Full controls                        |
| Drawing and teleprompter                  | Included                             | Included                             |
| AI-assisted editing                       | Not included                         | Included with the user's API key     |
| Project access, saving and recovery       | Always available                     | Always available                     |

Charge for polish and time saved, not reliable recording. The Free export restriction concerns the rendered output, never the resolution, frame rate or quality of the original recording.

## 2. Licensing and safety rules

- Monthly and yearly are public Pro offers. Lifetime is a private supporter arrangement by email, not a public purchase option. These durations grant the same proposed Pro feature set, not separate feature tiers.
- Existing policy allows two active installations per license, an offline receipt valid for up to 72 hours, and refresh after 24 hours. Term expiry may shorten that receipt. Lifetime still requires periodic verification.
- Provider usage is paid separately through the user's own AI-provider account/key. A Kelios license does not include unlimited AI credits.
- Never interrupt an already-started recording or export because of expiry or revocation. Enforce restrictions before starting a new paid action.
- Never delete, downgrade or overwrite original recordings, projects, paid-effect settings or edit history when a license expires.
- Keep opening, saving, recovery and manual basic editing available without Pro. After expiry, permit a Free-compatible export.
- Clearly identify Pro controls and preview-only effects before users spend time configuring them.
- A Free-compatible export must be an explicit choice. Use a temporary render configuration; do not silently remove Pro effects from the saved project.
- License keys remain usable under their existing validity rules without an email. Optional unverified email is contact metadata, not account ownership. Google/email-password login and verified account binding remain deferred.
- Retain existing hardware/resource safeguards. This plan does not introduce recording-duration, recording-count or recording-FPS paywalls.

## 3. Decisions to settle before implementation

- [x] Confirm the recovered feature matrix as the implementation policy, including the Free 720p export limit.
- [x] Define exactly which cursor/camera settings are basic defaults versus Pro styling; enumerate the native actions affected.
- [x] Define how 720p applies to portrait, landscape and custom-aspect output without stretching or cropping, and never upscale smaller sources unnecessarily.
- [x] Define Free-compatible export behavior for existing projects containing Smart Zoom, advanced styling or AI-generated edits. Previously committed edits/assets must remain preserved.
- [x] Define which AI actions require Pro, including proposal creation, retries and applying an already-created proposal after expiry. Manual edits remain Free; running requests need a deliberate safe-completion policy.
- [x] Decide how existing issued licenses receive the proposed Pro entitlements. Do not assume currently empty entitlement lists already grant features or mass-update existing licenses silently.
- [x] Implement the owner-approved transition: preserve existing valid keys and projects, grant explicit Pro entitlements, and provide no legacy receipt grandfathering. Installed-release wording acceptance remains a rollout test.
- Separate commercial decision (outside this implementation checklist): monthly/yearly pricing and private lifetime terms. No prices are recorded here; automatic billing is not part of this enforcement task.

## 4. Implementation checklist

Check an item only after implementation and verification. Keep user-test and release gates unchecked until they actually pass.

### Phase 1 — Shared feature policy

- [x] Define a single feature-policy mapping for Standard/High/Source export, Smart Zoom export/application, advanced cursor styling, advanced camera styling and AI editing.
- [x] Derive access from a verified native license receipt and approved entitlements, never a writable frontend Pro flag.
- [x] Map unactivated, active-online, active-offline, expired, revoked and needs-online-check states to clear access decisions.
- [x] Preserve valid offline access during network failures; do not extend expired receipts or grant Pro on verification errors.
- [x] Add tests for each license state and feature-policy decision.

### Phase 2 — Native enforcement

- [x] Enforce rendered-output resolution and export-mode access before starting export, including indirect callers.
- [x] Enforce Smart Zoom application/export access while retaining Free preview behavior and original recording quality.
- [x] Enforce the approved cursor/camera styling boundaries in recording, preview and export paths where applicable.
- [x] Enforce AI access at the native request/apply boundaries according to the approved policy, including retries and indirect actions.
- [x] Leave basic editing, speed controls, drawings, teleprompter, project opening/saving/recovery and original-media access ungated.
- [x] Capture the authorization decision for already-started work so later expiry/revocation cannot interrupt safe completion.

### Phase 3 — User experience

- [x] Label Pro controls consistently without turning the Settings screen into a pricing page.
- [x] Provide a focused activation/upgrade dialog for blocked actions, with a Free alternative where one exists.
- [x] Show Smart Zoom as preview-only for Free users and explain the export choice before rendering.
- [x] Provide an explicit Free-compatible export path that does not mutate the saved project or silently discard paid effects.
- [x] Handle loading/errors per action and retain user input and edits when activation or verification fails.
- [x] Explain expiry/revocation plainly while preserving access to the user's work.

### Phase 4 — Automated qualification

- [x] Automated Free-path qualification: preserve a 65-minute/360-FPS synthetic recording manifest through basic edits; check recording FPS/guard wiring and verify an actual Free rendered frame has no watermark. Hardware capture is a Phase 5 test.
- [x] Test Free export sizing for landscape, portrait, custom aspect ratios and sources smaller than the cap.
- [x] Test each signed Pro grant independently with online/offline receipts; reject Free/unknown grants, copied receipts and untrusted signers. Test the shared manual/indirect edit policy and native entrypoint guard wiring. Installed IPC interaction is a Phase 5 test.
- [x] Simulate failed refresh/offline operation, suspension with wall-clock advancement, elapsed-time expiry, cache reload/restart, clock rollback, expired and revoked states. Verify no renewed offline lease or unauthorized grants. Physical sleep/network testing is a Phase 5 test.
- [x] Test immutable authorization for started recording/export/AI work versus denied new work after expiry/revocation; verify the export worker does not recheck licensing. Confirm revoked cache access is invalidated before secure-store persistence can fail. Real active-job interactions are Phase 5 tests.
- [x] Reopen a synthetic Pro project through the native loader and perform a real FFmpeg Free-compatible export. Compare saved manifest and raw media byte-for-byte afterward; reopen again to confirm saved paid effects remain intact.
- [x] Test the approved entitlement migration using synthetic licenses before touching existing grants.
- [x] Run relevant native/UI/backend suites and production compilation checks; record exact results below. These do not substitute for installed-app tests.

### Phase 5 — User tests and rollout

Completion recorded from the owner's confirmation on 2026-10-13. These are owner-reported installed-app results and approval, not additional tests or deployment performed by the coding agent.

- [x] User-test Free and Pro flows in an installed Windows release, including activation, previews and blocked actions.
- [x] User-test expiry, device revocation/restoration, offline use and switching back to Free-compatible export.
- [x] Approve the existing-license transition and user-facing release notes.
- [x] Enable enforcement only after explicit rollout approval; document how to disable enforcement safely without undoing edits or deleting license history.

### Approved implementation details — 2026-10-13

- Free output fits within 1280×720 for landscape, 720×1280 for portrait, and 720×720 for square, including canvas padding. Preserve aspect ratio, even codec dimensions and smaller sources without upscaling.
- Free cursor: default 100%. Free camera: circle, basic size/position and mirroring. Pro adds other camera shapes/backgrounds and custom cursor size. Existing settings/projects are not reset on expiry.
- Free-compatible export requires an explicit checkbox and changes only the render snapshot: omit unpaid Smart Zoom, use the default cursor/camera mask, and retain cuts, speed changes, transcripts, generated media and already-baked source pixels. Baked pixels cannot be retroactively removed.
- New AI requests and standalone proposal preparations require Pro. Already-authorized requests/proposals can finish/apply within their existing cancellation, revision and lifetime checks; retries/new requests require current access. Undo/basic edits stay Free.
- Six signed grants: high_export, source_export, smart_zoom, advanced_cursor, advanced_camera, ai_editing. Never infer grants from plan name, empty receipts, frontend flags or development mode.
- Supabase migration 20261013101519_licensing_pro_entitlements.sql is applied remotely with the matching source version. Active valid keys were granted Pro; revoked keys were left revoked. New issuance and deliberate renewal inherit current plan grants. Keys, expiries and device limits were not changed.
- Cached empty receipts request an online refresh; there is no legacy receipt grandfathering. The verified local authorization view rechecks offline expiry and clock rollback without waiting for a network refresh.
- Controlled rollback means shipping a reviewed previous desktop build or reverting the enforcement call sites in a new release. No client-writeable environment switch grants Pro; never revoke keys or reset projects to roll back UI enforcement.
- Automated results: backend 19 passed; native suite 163 passed with three opt-in tests ignored; UI suite 46 passed; encoder suite 58 passed with three opt-in tests ignored. Earlier native policy/receipt/cache subset: 13 passed, one remote-fixture test ignored. Synthetic FFmpeg exports confirm the final landscape/square/portrait canvas cap with padding. Native optimized custom-protocol and WASM compilation passed. Dark/light activation-dialog fixtures passed at 320px and 480px, including autofocus, overflow and retained export choice. No desktop app was launched for this qualification.
- Coverage boundary: automated policy tests cover every license state and explicit grant, empty/unknown grants, fixed offline deadlines, simulated elapsed time/clock rollback, cached authorization during a pending refresh, and immutable authorized-job snapshots. Export tests cover render-only Free conversion without modifying saved effects. Installed-app qualification is separately recorded under the owner-confirmed Phase 5; unit tests alone are not equivalent evidence.
- Final batched verification (2026-10-13): optimized Windows `cargo check -p kelios --release --features custom-protocol --target x86_64-pc-windows-msvc --locked --offline` passed after the last recording/export boundary changes; `git diff --check` passed. Previously passing unchanged suites were not rerun. The updated desktop code is local, not yet packaged, installed or pushed.
- Phase 4 closeout (2026-10-13): nine new headless qualification tests passed in the full native suite: **163 passed, zero failed, three unrelated opt-in tests ignored**. Tests live in `src-tauri/src/app/licensing/qualification.rs` and the native export module. Synthetic receipt signing keys are accepted only by a test-compiled verifier; shipping verification still uses the pinned public key. The Free export test checks actual decoded blue-frame pixels for watermark contamination and checks raw/manifest bytes for mutation. The complete automated Phase 4 is checked; installed-app and real hardware scenarios remain explicitly in Phase 5.
- Final optimized Windows custom-protocol compilation after the Phase 4 changes passed, as did whitespace validation. No unchanged UI/backend/encoder suite was rerun during closeout. Pricing and optional expansion features are not part of Phase 4 completion.
- Phase 5 was subsequently confirmed complete by the owner. This confirmation does not mean the coding agent packaged, installed, pushed or publicly deployed a build. Commercial pricing and real-provider qualification remain separate from this checklist; no paid requests were authorized. The expansion backlog below is not implemented by completing the core enforcement phases.

## 5. Capability audit and expansion backlog

Code audit: 2026-10-13 (Asia/Manila). These statuses describe implementation found in source, not installed-app, audio-quality or live-provider qualification. Approved capabilities are now gated at native boundaries. New suggestions below are candidate additions; do not advertise unfinished features or enable paid restrictions merely because they appear here.

| Suggested feature               | Current capability                                                                                                                                               | Remaining work                                                                                                                                                                                                        |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Smart Zoom / drag-aware framing | Native Pro application/export gates and Free preview implemented                                                                                                 | Installed-release interaction qualification                                                                                                                                                                           |
| High/source-quality export      | Free final canvas capped at 720p; Pro High/Source gates implemented                                                                                              | Installed-release export qualification                                                                                                                                                                                |
| Cursor/camera styling           | Approved default/custom split enforced natively, including recording and export                                                                                  | Installed-release styling qualification                                                                                                                                                                               |
| AI-assisted editing             | Native Pro gates for new requests; bounded authorized jobs can complete                                                                                          | Installed-release and real-provider qualification; no paid requests authorized                                                                                                                                        |
| Automatic captions | Whole edited-track provider transcription, review/apply, editable captions and preview/export implemented | Installed-app and separately authorized paid-provider qualification |
| Automatic cleanup | Local RNNoise VAD + amplitude quiet-gap analysis and optional transcript repetition suggestions; explicit reviewed cuts | Real speech/noise false-positive qualification; never perfect silence/mistake detection |
| One-click social versions | Render-copy social crops, actual composed sample previews, camera bounds and caption-safe canvas layout | Installed-app framing review across real content; no subject-detection claim |
| Saved branded presets | Named versioned settings presets, previews, atomic save/delete and undoable apply; preferred export quality | Installed-app save/load/delete qualification; no logo/media template system is claimed |
| Voice cleanup | Free recorder cleanup plus Pro existing/imported voice enhancement and temporary custom A/B playback implemented | Installed voice/chicken-noise quality and synchronization qualification |
| Batch export | Selected-project serial multi-format queue, per-job progress/cancel/retry, failure isolation and safe filenames implemented | Installed queue/multi-project interaction qualification |

Source evidence:

- [Recorded Smart Zoom](../crates/kelios-project/src/auto_zoom.rs) and [live focus](../crates/kelios-focus/src/lib.rs).
- [Editor export quality](../crates/kelios-encode/src/editor_export.rs) and [native export task handling](../src-tauri/src/app/commands/editor_export.rs).
- [Canvas, transcript and caption controls](../src/app/features/editor/editor_tools_panel.rs), [transcript import](../src-tauri/src/app/commands/editor_transcript.rs) and [caption export](../crates/kelios-encode/src/editor_caption_export.rs).
- [Selected-range analysis/transcription](../src-tauri/src/app/commands/editor_ai_analysis.rs) and [transcription adapter](../src-tauri/src/app/ai/transcription.rs).
- [Microphone processing controls](../src/app/components/audio_settings.rs) and [Windows voice processing](../crates/kelios-audio/src/windows/voice.rs).

### Expansion priorities and checklist

Owner authorized completing these additions as licensed features on 2026-10-13. Implementation order: automatic captions → reviewable cleanup → branded presets → social versions/batch export → post-recording enhancement. Existing manual tools, recorder noise processing and basic audio processing stay Free; completing the old Phase 5 does not qualify newly added workflows.

- [x] Audit the suggested Pro capabilities against current source and distinguish existing, partial and missing workflows.
- [x] Owner approved the expansion as licensed features. Manual captions/import/corrections, manual cuts/canvas controls and existing recorder Standard/Studio processing remain Free. New automation is Pro; provider-based generation also requires the user's own key and explicit upload consent.
- [x] Owner approved retaining Free 720p; no 1080p Free expansion is authorized.
- [x] Automatic captions contract: user chooses an audio track and compatible model on the selected OpenAI-format provider; explicit audio-upload approval is mandatory, BYOK charges apply, Claude-format audio is unsupported and no local ASR is claimed. Process source chunks up to 120 seconds, reconcile each through the edited clip clock (cuts/speed/gaps), retain a revision-owned draft, and explicitly apply with Undo and editable word/segment controls. Silence produces no invented captions. No paid qualification requests are authorized.
- [x] Automatic captions: whole edited-track generation with explicit upload consent, model selection on the configured provider, cancellable chunked work, revision/provider ownership, progress and review/apply; editable caption results and existing preview/export. Synthetic timing tests cover long recordings, speed changes and source cuts. Live paid-provider qualification remains excluded.
- [x] Automatic cleanup: offline RNNoise voice-activity plus independent amplitude assessment identifies conservative quiet gaps with speech margins; timed transcripts optionally identify repeated phrases. Every suggestion is review-only, selected explicitly and applied as a single undoable linked-track edit; no claim of perfect silence or mistake detection.
- [x] Automatic cleanup: tests cover intentional pauses, repeated phrases, amplitude/VAD agreement, loud inputs, cancellation, explicit selection, merged/reverse-ordered cuts and source preservation. Native revision ownership rejects stale reviews; existing edit/history tests cover synchronization and Undo.
- [x] Branded presets: named atomic save/list/delete and preview/apply for canvas color/aspect, camera layout/mask, cursor size, caption style and preferred export quality. Versioned settings-only presets have no external media dependencies; apply preserves source assets and is undoable. Unknown fields/versions and invalid settings are rejected.
- [x] Social versions: render-only 16:9/square/portrait crops initialized from the first Smart Zoom focus or center, bounded camera placement and canvas-relative captions. Actual composed sample previews precede crop approval; this is not subject detection. Saved projects remain unchanged. Synthetic FFmpeg outputs and geometry tests passed.
- [x] Batch export: selected-project, multi-format serial queue with native export authorization, shared render reservation, read leases, per-item progress/cancel/retry, safe unique filenames and failure isolation. Retries recheck Pro and regenerate only the exact failed/canceled project-format pairs; source files and successful outputs are preserved.
- [x] Post-recording voice enhancement: optional local RNNoise/DeepFilterNet3 on existing/imported voice audio, streamed canonical decoding, cancellable inference, temporary Original/Processed comparison through the custom player and explicit apply. Derived project-owned audio retains the original asset, duration and edits; Undo restores the original. Studio leveling is optional; system audio is excluded.
- [ ] User-qualify the newly added workflows in an installed Windows build, including real voice/noise quality, rapid navigation, multi-project retries and provider transcription when paid requests are separately approved. The owner's earlier Phase 5 confirmation covers the prior core implementation, not these newly added screens.
- [x] Apply the shared native Pro policy and safe-expiry rules: creator automation uses the signed ai_editing grant (all approved Pro plans already carry it); exports/styling also require their specific grants. Accepted caption/voice/queue jobs retain authorization to finish, while new actions/retries require current access. Free recorder processing and manual tools remain ungated.

### Expansion implementation evidence — 2026-10-13

- Native creator qualification: actual serial FFmpeg renders with a missing middle input verify failure isolation; cancellation preserves sources and does not publish a canceled output; exact retry recipes avoid exporting successful jobs or expanding format combinations. Both offline models preserve audio length/raw bytes and observe cancellation. Presets reject unknown fields and contain no project media paths. Native authorization/consent/revision wiring is checked separately from installed IPC testing.
- Full native, project, audio and encoder suites passed during the expansion batch; project suite: 94 passed. The latest creator subset has five tests. UI suite: 47 passed; WASM and optimized Windows custom-protocol compilation passed. Unchanged backend suites were not rerun; no Supabase schema/keys/expiry changes were needed for these features.
- Dialog geometry fixtures passed 24 combinations across captions/cleanup/presets/queue, dark/light and 320/480/900px. Captions fixture was visually inspected; close-button width, centering, raised-surface colors and narrow footer overflow were corrected. Fixtures do not substitute for running the installed app.
- No desktop/dev app, paid provider request, microphone capture or installer was launched for this expansion. Provider tests use timestamp fixtures and the existing adapter contract; Postman CLI/workspace simulation was not used. New code is local, not packaged, installed or pushed.

### Offline voice-processing follow-up — RNNoise and DeepFilterNet3

Updated 2026-10-13 following the owner's report of choppy live processing and request for two selectable local models. This changes audio implementation, not the Free/Pro matrix or enforcement rollout.

- [x] Offer RNNoise and DeepFilterNet3 as independently selectable, autosaved noise suppression backends, with stable IDs for adding more models later.
- [x] Remove Windows live neural processing, inference queues, overload fallback and model-related writer delay. Recording captures raw microphone audio.
- [x] Run the chosen suppressor after Stop on a background finalization worker, before exposing the completed project to editing/export.
- [x] Standard uses noise suppression alone (no extra voice leveling). Studio additionally applies leveling, EQ and compression; Off preserves raw audio.
- [x] Keep original microphone audio. Write a separate processed WAV; never send system audio through the speech model.
- [x] For combined recordings, preserve the original raw MP4/MKV and raw stems; editor preview/export use the processed mixed WAV.
- [x] Save the raw separate-media project before cleanup, then atomically publish derived audio. Failed cleanup keeps the raw project and displays a warning.
- [x] Add temporary Audio-settings mic testing: Record → Stop → process → playback/retake. Uses the selected microphone, volume, backend and mode. No files or Projects entry; 30-second maximum applies only to tests.
- [x] Cancel capture/processing and pause/release temporary playback on leaving Audio settings; isolate request IDs and restore the idle meter.
- [x] Stabilize the test action across capture/processing/retakes: one fixed-width button, reserved playback space, and monotonic status transitions that reject delayed polls/stop acknowledgements. Replace built-in audio controls with custom play/pause/replay, seeking and elapsed/total time. Frontend suite now passes 45 tests; rendered layout fixtures pass at 320/480px in both themes. Installed-app audio interaction checks remain open below.
- [x] Embed/pin DeepFilterNet3 and bundle/check the upstream MIT license, attribution and model checksum.
- [x] Offline audio and engine regressions pass: 29 audio tests (one timing benchmark intentionally ignored) and 32 engine tests. Coverage includes both suppressors' partial-frame duration, cancellation, raw-file preservation, malformed input and synchronized mixed/stem writing.
- [x] Native mic-test lifecycle and backend settings-migration tests pass. Full native suite: 148 passed, three existing opt-in tests ignored. Frontend: 42 tests passed; native and WASM compilation and the embedded-model/license verifier passed. Hardware capture/playback and installed-release qualification remain open below.
- [x] User-test microphone recording/playback, retakes, rapid navigation, selected-device failure and cancellation in the installed Windows app.
- [x] User-test simultaneous real voice/chicken noise with both models, normal recording pause/resume, stop, source toggles and preview/export A/V synchronization.
- [x] Stress-test long takes and low-resource hardware. Synthetic fixtures are not proof of artifact-free voice or Maono-equivalent animal suppression.

Evidence: [offline model adapter](../crates/kelios-audio/src/windows/deep_filter.rs), [file/sample processing](../crates/kelios-audio/src/windows/offline.rs), [voice processor](../crates/kelios-audio/src/windows/voice.rs), [mic test commands](../src-tauri/src/app/commands/microphone_test.rs), [Audio test UI](../src/app/components/microphone_test.rs), and [distribution verifier](../scripts/verify-deepfilternet-distribution.mjs). Enhancement of existing/imported audio remains a separate unimplemented workflow.

## 6. Tracking and related plans

- [x] Recover the original feature recommendation from conversation history.
- [x] Save the feature matrix, safeguards, open decisions and implementation checklist in this document.
- [x] Start feature-enforcement implementation after explicit instruction and required policy decisions.

The [Supabase licensing production plan](SUPABASE_LICENSING_PRODUCTION_PLAN.md) tracks license-management infrastructure and its operational gates. This document tracks the Free / Pro feature split and actual enforcement. Account-bound licensing, automatic billing, in-app updates and copying existing raw keys from the admin list are separate work; do not add them implicitly.
