# AI privacy and retention

Kelios keeps projects/media local. AI inference is a separate, optional request
to the selected provider; its billing and retention policies apply. No claim
of absolute provider confidentiality or offline cloud inference is made.

## Outgoing data

Send authorizes your instruction, bounded successful conversation history and
necessary project structure for the selected profile. Native tools use opaque
IDs, not original filesystem paths or private display names. Private notes,
teleprompter scripts, clipboard contents and credentials are excluded.

Ordinary chat sends neither transcript nor analysis grants. The Analyze UI was
removed. The retained native analysis service is not a model tool or advertised
chat feature; its separate range/upload restrictions are specified in
[AI_ANALYSIS_API_CONTRACT.md](AI_ANALYSIS_API_CONTRACT.md).

API format choices are OpenAI and Claude; compatible services use those formats.
HTTPS is required; redirects and credential-bearing endpoint URLs are refused.
Changing endpoint/protocol requires a new credential association. There is no
silent provider/model fallback.

## Local retention

| Data | Retention |
|---|---|
| API keys | Windows Credential Manager until replaced/removed; no plaintext fallback or saved-key access from the WebView |
| Profiles and approval mode | Non-secret local application preferences; missing/invalid approval defaults to review |
| Chat | Bounded editor-session memory; not persistent saved conversations |
| Reasoning | Readable provider summaries may be shown; private/encrypted blocks are not exposed or placed in cross-request history |
| Pending authority | Native request/session/revision/config scoped; revoked by relevant changes or cancellation |
| Project edits and generated assets | Existing project persistence; originals unchanged; immutable versions retained for history/recovery |
| Undo/Redo | Current editor session only |
| Transaction receipts | Bounded durable native records for idempotent Apply/recovery; expired/stale authority cannot revive through eviction |
| Connection diagnostics | Fixed safe metadata only; three bounded files, no raw bodies/paths/keys |
| Retained analysis service | Memory-only bounded metadata/results; no current chat attachment UI; exact limits in its contract |

## Approval and cancellation

Ask for approval requires Apply changes. Full access permits automatically
applying valid supported editor proposals, not arbitrary files, export,
credentials, recording settings or media uploads. Native checks remain the
same. Revocation takes effect in memory even if saving fails; save retry must
also repair the persisted mode. Cancellation cannot recall information already
sent or undo an already committed edit.

Removing an AI key does not disable manual recording, editing or export. Remote
Markdown images are not fetched automatically; external destinations remain
user-controlled and validated. A future saved-chat/telemetry feature requires a
separate product decision.

This describes current implementation. Live-provider, installed failure,
canary/privacy and hardware acceptance remain governed by the
[active release checklist](AI_EDITING_PRODUCTION_PLAN.md), not certified by this document.
