# Kelios — Free / Pro feature enforcement plan

Created: 2026-10-13 (Asia/Manila)

Status: **Planning only. No feature restrictions are enabled.**

This preserves the final Free / Pro recommendation from the 2026-10-12 conversation, recovered from conversation history on 2026-10-13. The owner requested saving it as a trackable plan. Saving this document is not authorization to implement or enable restrictions. Pricing and the remaining behavior choices below are still open.

The existing license-management system is separate from feature enforcement. Activation, expiry, device limits, signed offline verification, revocation and device restoration exist; they do not currently unlock or block editing features.

## 1. Feature matrix

| Feature | Free | Pro |
|---|---|---|
| Screen/window recording, camera and audio | Included | Included |
| Recording duration, count and FPS | No artificial limits; hardware-based | Same |
| Original recording quality | Preserved | Preserved |
| Basic cuts, trimming and speed changes | Included | Included |
| Export | Standard, up to 720p | Standard, High and Source resolution |
| Watermark | None | None |
| Smart Zoom and drag-aware framing | Preview only | Apply and export |
| Cursor and camera styling | Basic defaults | Full controls |
| Drawing and teleprompter | Included | Included |
| AI-assisted editing | Not included | Included with the user's API key |
| Project access, saving and recovery | Always available | Always available |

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

- [ ] Confirm the recovered feature matrix as the implementation policy, including the Free 720p export limit.
- [ ] Define exactly which cursor/camera settings are basic defaults versus Pro styling; enumerate the native actions affected.
- [ ] Define how 720p applies to portrait, landscape and custom-aspect output without stretching or cropping, and never upscale smaller sources unnecessarily.
- [ ] Define Free-compatible export behavior for existing projects containing Smart Zoom, advanced styling or AI-generated edits. Previously committed edits/assets must remain preserved.
- [ ] Define which AI actions require Pro, including proposal creation, retries and applying an already-created proposal after expiry. Manual edits remain Free; running requests need a deliberate safe-completion policy.
- [ ] Decide how existing issued licenses receive the proposed Pro entitlements. Do not assume currently empty entitlement lists already grant features or mass-update existing licenses silently.
- [ ] Decide rollout/grandfathering policy for existing installations and projects, and approve the activation/upgrade wording.
- [ ] Set monthly/yearly pricing and private lifetime terms separately. Automatic billing is not part of this enforcement task.

## 4. Implementation checklist

Check an item only after implementation and verification. Keep user-test and release gates unchecked until they actually pass.

### Phase 1 — Shared feature policy

- [ ] Define a single feature-policy mapping for Standard/High/Source export, Smart Zoom export/application, advanced cursor styling, advanced camera styling and AI editing.
- [ ] Derive access from a verified native license receipt and approved entitlements, never a writable frontend Pro flag.
- [ ] Map unactivated, active-online, active-offline, expired, revoked and needs-online-check states to clear access decisions.
- [ ] Preserve valid offline access during network failures; do not extend expired receipts or grant Pro on verification errors.
- [ ] Add tests for each license state and feature-policy decision.

### Phase 2 — Native enforcement

- [ ] Enforce rendered-output resolution and export-mode access before starting export, including indirect callers.
- [ ] Enforce Smart Zoom application/export access while retaining Free preview behavior and original recording quality.
- [ ] Enforce the approved cursor/camera styling boundaries in recording, preview and export paths where applicable.
- [ ] Enforce AI access at the native request/apply boundaries according to the approved policy, including retries and indirect actions.
- [ ] Leave basic editing, speed controls, drawings, teleprompter, project opening/saving/recovery and original-media access ungated.
- [ ] Capture the authorization decision for already-started work so later expiry/revocation cannot interrupt safe completion.

### Phase 3 — User experience

- [ ] Label Pro controls consistently without turning the Settings screen into a pricing page.
- [ ] Provide a focused activation/upgrade dialog for blocked actions, with a Free alternative where one exists.
- [ ] Show Smart Zoom as preview-only for Free users and explain the export choice before rendering.
- [ ] Provide an explicit Free-compatible export path that does not mutate the saved project or silently discard paid effects.
- [ ] Handle loading/errors per action and retain user input and edits when activation or verification fails.
- [ ] Explain expiry/revocation plainly while preserving access to the user's work.

### Phase 4 — Automated qualification

- [ ] Test Free recording/manual editing and verify no artificial recording limits or watermark were introduced.
- [ ] Test Free export sizing for landscape, portrait, custom aspect ratios and sources smaller than the cap.
- [ ] Test each Pro feature with valid online/offline receipts and reject unauthorized native/indirect calls.
- [ ] Test network outage, sleep/resume, clock changes, expired receipts and revoked licenses without granting unauthorized access.
- [ ] Test expiry/revocation during recording, export and any approved in-flight AI operation; preserve safe completion.
- [ ] Test reopening and Free-compatible exporting of existing Pro projects without modifying originals or saved effects.
- [ ] Test the approved entitlement migration using synthetic licenses before touching existing grants.
- [ ] Run relevant native/UI/backend suites and production compilation checks; record exact results.

### Phase 5 — User tests and rollout

- [ ] User-test Free and Pro flows in an installed Windows release, including activation, previews and blocked actions.
- [ ] User-test expiry, device revocation/restoration, offline use and switching back to Free-compatible export.
- [ ] Approve the existing-license transition and user-facing release notes.
- [ ] Enable enforcement only after explicit rollout approval; document how to disable enforcement safely without undoing edits or deleting license history.

## 5. Capability audit and expansion backlog

Code audit: 2026-10-13 (Asia/Manila). These statuses describe implementation found in source, not a new installed-app, visual, audio-quality or live-provider qualification. Existing functionality is not currently Pro-gated. New suggestions below are candidate additions; do not advertise unfinished features or enable paid restrictions merely because they appear here.

| Suggested feature | Current capability | Remaining work |
|---|---|---|
| Smart Zoom / drag-aware framing | Implemented in the live focus and recorded-project zoom paths | Pro enforcement and explicit Free preview-only behavior |
| High/source-quality export | Standard targets 1280×720, High targets 1920×1080, Source preserves source dimensions | Pro enforcement; separately decide whether Free Standard should instead allow 1080p |
| Cursor/camera styling | Existing styling and layout controls | Enumerate basic versus advanced controls, then enforce the approved split |
| AI-assisted editing | Existing provider-backed proposal/edit workflow | Pro enforcement and broader real-provider qualification |
| Automatic captions | Manual captions, SRT/VTT import, transcript corrections, three caption styles and caption export exist. Selected-range cloud transcription infrastructure exists | Simple whole-video generation workflow, provider/model selection, progress/cancellation and integration into editable captions; do not mistake range-analysis infrastructure for a finished automatic-caption product |
| Automatic cleanup | Range removal, transcript-linked cuts and audio-amplitude measurements exist | Reliable silence/pause and repeated-section detection, reviewable candidates and safe linked-track cuts. Current amplitude evidence explicitly does not claim speech/silence/mistake detection |
| One-click social versions | Manual Source/16:9/1:1/9:16 canvas switching exists | Per-format automatic reframing, layout/caption adjustment and exporting several versions from one recording |
| Saved branded presets | No reusable user-defined branding/project-preset workflow found; built-in styles, shape presets and saved recorder preferences are not that feature | Save/load named combinations of backgrounds, camera/cursor styling, captions and export settings |
| Voice cleanup | Recording-time microphone processing exists: Standard noise reduction/leveling; Studio additionally applies speech EQ/compression | Post-recording enhancement of existing/imported audio, reviewable controls and audio-quality qualification; do not rebuild the existing microphone pipeline unnecessarily |
| Batch export | Current native export rejects another running editor export; no multi-project export queue found | Project selection, per-job settings/progress, queue cancellation, isolated failures and multi-format scheduling |

Source evidence:

- [Recorded Smart Zoom](../crates/kelios-project/src/auto_zoom.rs) and [live focus](../crates/kelios-focus/src/lib.rs).
- [Editor export quality](../crates/kelios-encode/src/editor_export.rs) and [native export task handling](../src-tauri/src/app/commands/editor_export.rs).
- [Canvas, transcript and caption controls](../src/app/features/editor/editor_tools_panel.rs), [transcript import](../src-tauri/src/app/commands/editor_transcript.rs) and [caption export](../crates/kelios-encode/src/editor_caption_export.rs).
- [Selected-range analysis/transcription](../src-tauri/src/app/commands/editor_ai_analysis.rs) and [transcription adapter](../src-tauri/src/app/ai/transcription.rs).
- [Microphone processing controls](../src/app/components/audio_settings.rs) and [Windows voice processing](../crates/kelios-audio/src/windows/voice.rs).

### Expansion priorities and checklist

Recommended order: finish automatic captions → implement reliable cleanup → add branded presets → add multi-format/batch export. Post-recording voice enhancement is a separate extension of existing audio processing. This backlog does not authorize implementing everything at once or changing the original feature matrix automatically.

- [x] Audit the suggested Pro capabilities against current source and distinguish existing, partial and missing workflows.
- [ ] Approve which candidate additions belong in Pro and what basic/manual equivalents remain Free. Decide recording-time Standard/Studio audio treatment separately; do not gate existing audio processing silently.
- [ ] Decide whether to retain the original Free 720p recommendation or revise it to Standard 1080p; the feature matrix above remains unchanged until that decision.
- [ ] Automatic captions: define local versus provider processing, required consent, provider costs, whole-video chunking, timing reconciliation and correction UI; do not assume a local transcription engine already exists.
- [ ] Automatic captions: implement generation with per-action progress/cancellation, editable results, caption preview/export and tests for long videos, speed changes and cuts.
- [ ] Automatic cleanup: implement reliable detection and reviewable cut suggestions, clearly distinguish silence from intentional pauses, and preserve screen/camera/audio/drawing/zoom/caption synchronization.
- [ ] Automatic cleanup: test false positives, cancel/retry behavior, undo and preserving the user's intended content; do not treat low amplitude alone as proof that a section should be deleted.
- [ ] Branded presets: implement named save/load/delete, project-independent assets/settings, compatibility validation and previews without overwriting original media.
- [ ] Social versions: implement per-format layout/caption-safe reframing and explicit output previews while keeping the source project unchanged.
- [ ] Batch export: implement a serialized resource-aware queue with per-item progress, cancel/retry, safe filenames and failure isolation; reuse native export validation rather than launching competing uncontrolled encoders.
- [ ] Post-recording voice enhancement: implement optional non-destructive processing, comparison preview and consistent export behavior for existing/imported audio.
- [ ] Qualify all added workflows with automated tests and installed Windows user tests before selling them as available Pro features.
- [ ] Apply the shared native license policy and safe-expiry rules to each addition only after its feature boundaries and rollout are approved.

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
- [ ] User-test microphone recording/playback, retakes, rapid navigation, selected-device failure and cancellation in the installed Windows app.
- [ ] User-test simultaneous real voice/chicken noise with both models, normal recording pause/resume, stop, source toggles and preview/export A/V synchronization.
- [ ] Stress-test long takes and low-resource hardware. Synthetic fixtures are not proof of artifact-free voice or Maono-equivalent animal suppression.

Evidence: [offline model adapter](../crates/kelios-audio/src/windows/deep_filter.rs), [file/sample processing](../crates/kelios-audio/src/windows/offline.rs), [voice processor](../crates/kelios-audio/src/windows/voice.rs), [mic test commands](../src-tauri/src/app/commands/microphone_test.rs), [Audio test UI](../src/app/components/microphone_test.rs), and [distribution verifier](../scripts/verify-deepfilternet-distribution.mjs). Enhancement of existing/imported audio remains a separate unimplemented workflow.

## 6. Tracking and related plans

- [x] Recover the original feature recommendation from conversation history.
- [x] Save the feature matrix, safeguards, open decisions and implementation checklist in this document.
- [ ] Start feature-enforcement implementation after explicit instruction and required policy decisions.

The [Supabase licensing production plan](SUPABASE_LICENSING_PRODUCTION_PLAN.md) tracks license-management infrastructure and its operational gates. This document tracks the Free / Pro feature split and actual enforcement. Account-bound licensing, automatic billing, in-app updates and copying existing raw keys from the admin list are separate work; do not add them implicitly.
