# AI privacy and local retention specification

Phase 0 design — October 8, 2026. Phase 3 update, October 9: secure credentials,
fixed native connection requests, synthetic-probe consent and metadata-only
diagnostics are implemented. Phase 4 now adds explicit editing requests with
request/revision/configuration-scoped structural and transcript permissions,
native proposal review and user-only Apply. Media sampling/analysis remains
disabled. See `AI_PHASE_3_PROGRESS.md` and `AI_PHASE_4_PROGRESS.md`; this remains
the full target privacy specification,
not a claim that all future analysis/cache controls exist today.

## Local-first boundary

Provider-profile update, October 9: setup now supports multiple endpoint/model
profiles (OpenAI, Anthropic, OpenRouter, or OpenAI-compatible APIs). New saved
profiles use standard provider/account policies; the routing dropdown and
Kelios-enforced ZDR filters are removed. Existing legacy settings require Save
to migrate; the setup disclosure explains the policy before saving. No provider
or model is silently substituted after a failed request.

Each profile has a separately named Windows Credential Manager key. Changing
the endpoint/protocol requires a new key and creates a separate profile; a key
is never automatically forwarded to a newly selected destination. HTTPS is
required, redirects are refused, and query/fragment/embedded credentials are
not accepted in endpoint URLs. Profile metadata contains no API keys.

The chat keeps a bounded, in-memory thread. Each approved request sends recent
user/assistant messages and fresh project structure. No reasoning or prior tool
results are included in cross-request history. Transcript permission changes
exclude earlier replies from future history; changing projects clears the thread.
Native tool-round reasoning continuity remains private to that single request.
Composer simplification: Send/Enter initiates the structural request; there is
no extra checkbox or context panel. The composer no longer provides transcript
grants: it sends no transcript text or media sampling. Provider/data policy
disclosure remains in model settings, not repeated beside every message.
See `AI_MODEL_PROFILES.md` for implementation and uncompleted acceptance checks.

Kelios keeps projects and media local. With OpenRouter configured, approved context leaves the device for inference. No Supabase or Kelios-hosted storage is required. OpenRouter account settings and downstream inference-provider policies still apply; Kelios cannot promise absolute confidentiality after transmission.

OpenRouter documents opt-in prompt/response logging and separate request metadata collection. Downstream providers have their own policies. The implementation must disclose that distinction and must not equate “no Kelios cloud storage” with “no provider processing or retention.” [OpenRouter data collection](https://openrouter.ai/docs/guides/privacy/data-collection), [provider policies](https://openrouter.ai/docs/guides/privacy/provider-logging)

## Local retention decisions

| Data | Where / retention | Deletion behavior |
|---|---|---|
| OpenRouter key | Windows Credential Manager until user removes/replaces it | Native Remove deletes credential; best-effort memory cleanup; never plaintext |
| Provider/model choice | Non-secret local app preferences | Reset AI configuration removes preferences |
| Chat text | Memory only, tied to editor session | Drop on editor exit/project switch; no saved chat by default |
| Unapplied proposals/approval authority | Native session-owned memory | Invalidate on revision/session/model/key/permission change or cancel |
| Applied project edits | Existing local project/cache persistence | Normal project retention; source files remain unchanged |
| Transaction journal/Apply receipt | Authorized local project/cache metadata | Retain newest 100 receipts and recovery records needed by active/history state; cleanup only after confirmed recovery/replay horizon |
| Analysis cache | Local app cache, max 256 MiB | LRU eviction, explicit Clear AI cache, invalidate changed inputs |
| Temporary media excerpts | Local request-owned temp directory | Cleanup at success/cancel/error; safely scoped startup cleanup after crashes |
| Redacted diagnostics | Local bounded ring/rotation, max 6 MiB | Clear diagnostics; no sensitive bodies/paths/keys |
| Original recordings/imported assets | Existing local ownership | AI never deletes, edits bytes, or garbage-collects originals |
| Generated assets | Immutable local versions | Keep versions used by project/history/recovery; safe orphan cleanup only |

Receipt eviction must not weaken replay protection: expired approvals are unusable, and stale epoch/revision requests are rejected even when an old receipt is no longer retained. Receipt limits and session-only Undo limitations must be tested together.

## Context permissions

Default before configuration/consent: no AI network requests.

| Context | Permission | Native restrictions |
|---|---|---|
| User instruction + necessary timeline/settings structure | Confirm on first use; show provider/model | Opaque IDs, no absolute paths/private display names; bounded summary |
| Transcript/caption text | Separate project/request approval | Only approved transcript/ranges; indicate omissions |
| Video frames | Separate explicit approval | Up to 8 selected samples with timestamps; no live desktop capture |
| Audio | Separate explicit approval | Selected range ≤120 seconds/16 MiB; no automatic whole-recording upload |
| Private notes / teleprompter / clipboard / credentials | Never available to editor tools | Excluded from context builder regardless of model requests |
| Original filesystem paths / arbitrary files | Never available to model | Native authorized asset resolver only |

Permissions are bound to provider/model, project/session identity, context type, approved ranges, and current request. Recheck before every tool dispatch/upload. A model cannot grant its own permission or expand ranges. Changing the approved request invalidates old consent.

No automatic entire-video upload. Long-media analysis must use separately disclosed/approved bounded chunks, not covertly bypass the range limit.

## Draft UI copy

First-use consent:

> AI requests send your instruction and selected project information to OpenRouter and its inference provider. Your recordings stay on this device unless you separately approve selected frames or audio. Provider policies and usage charges apply. Private notes, teleprompter scripts, and API keys are not included.

Transcript permission:

> Send the selected transcript text for this request? Spoken content may contain private information. Only the listed ranges will be included.

Frame/audio permission:

> Send these selected samples to analyze the video? Review the timestamps and size first. Samples can contain personal information. Canceling stops further work but cannot recall content already sent.

Apply confirmation:

> Apply these changes to the current project? Original media will not be modified. This proposal becomes one Undo step. Review timing, linked audio/camera effects, and output dimensions before applying.

## Safety requirements

- API input is masked; do not expose a saved key to the WebView. Clear typed key after native storage.
- Key verification sends the key only in native HTTPS authentication, never a model prompt.
- Provider response/logging failures may contain sensitive data; use safe error categories, not raw error bodies.
- No auto-rendered remote Markdown images/HTML; no URL-based media lookup from a tool response.
- No provider web-search/server-tool plugins; inference privacy settings do not secure arbitrary third-party tools.
- Windows screen recordings can contain private content. Sample selection is not automatic redaction; warn users and offer omission before sending.
- Removing a key or disabling AI leaves recording/manual editing/export functional.
- Future saved conversations/telemetry require a separate product decision and opt-in; they are not included in this release scope.

Implementation verification belongs to Phases 1–6. This specification alone does not establish privacy protection.
