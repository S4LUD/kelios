# AI privacy and retention

Kelios keeps projects/media local. AI inference is a separate, optional request
to the selected provider; its billing and retention policies apply. No claim
of absolute provider confidentiality or offline cloud inference is made.

## Outgoing data

Send authorizes your instruction, bounded successful conversation history and
necessary project structure for the selected profile. Native tools use opaque
IDs, not original filesystem paths or private display names. Private notes,
teleprompter scripts, clipboard contents and credentials are excluded.

The assistant can read all tracks, captions and registered media through its
tools by default. No Add media context button, Include captions checkbox, manual
range dialog or clip selection is required. Selection and the playhead are focus
hints. Sending a message includes structure and these hints, not a batch of images,
video or all caption text.

Typing `@` searches timeline items locally. Selected attachments send opaque item
IDs, their chosen display labels and current structural timing, not source paths,
media bytes or caption text. They identify the requested targets without changing
timeline selection or limiting the assistant to those tracks. Native code rejects
deleted/unregistered targets. Caption and visual reads still use the existing
permission mode. Reference IDs/labels are saved with local chat and included in
manual chat export/import; restored references are history, never edit authority.

The assistant maintains one in-memory timeline inspection for the current editor
session/revision. It covers every track's structural metadata, placed assets,
caption bounds, narration-guide bounds, links, holds and element settings. It
contains no source pixels, audio samples, paths, private titles or caption text.
Each request receives a bounded inline inspection with explicit continuation
offsets when needed. Manual edits, AI Apply, Undo/Redo and reopening another
session invalidate the previous revision's cache before it can be reused.
Successful metadata/text tool reads may also be reused for the same revision
and exact transcript permission scope; no pending sandbox edit is cached as
saved state. Cached caption text is only included automatically under current
Full access. Ask for approval still gates caption reads in each new request.
Unused library assets are never included automatically from earlier reads.
This inspection is not persisted, exported with chat or a claim that the model
watched/listened to the media. Provider context limits may require paginated reads.

Bundled editing skills are local, versioned playbooks loaded through
`get_editing_skill`. They add tool-use guidance without granting access or running
edits. They cannot load arbitrary files, install skills or change approval mode.

Caption text and exact images/video frames are read on demand for the user's
request. **Ask for approval** pauses before sending requested caption text or
images to the selected provider. **Full access** permits those relevant reads
directly. Caption permission lasts only for that request and revision; declining
it prevents further caption reads in that message. Each new image/frame request
is separately reviewed in Ask for approval mode. The assistant cannot widen access
to arbitrary files, other projects, notes or the desktop.

Visual requests specify registered project IDs and exact timestamps. Only
normalized source pixels reach the provider, not a whole video or rendered editor
composition. Each message shares eight images/frames and 4 MiB of raw preview
bytes. Already-sent images are reused within that message. Exact limits and the
retained compatibility analysis APIs are in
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
| Chat | Saved atomically in local app-data, separately for each opened project path. Opening another PC/project does not transfer chat. Manual JSON export/import merges conversations; opening/importing does not contact a model. |
| Reasoning | Displayed readable thinking and tool names are retained with local chat; private/encrypted blocks are not exposed or saved. Thinking is not sent as cross-request conversation context. |
| Pending authority | Native request/session/revision/config scoped; revoked by relevant changes or cancellation |
| Project edits and generated assets | Existing project persistence; originals unchanged; immutable versions retained for history/recovery |
| Undo/Redo | Current editor session only |
| Transaction receipts | Bounded durable native records for idempotent Apply/recovery; expired/stale authority cannot revive through eviction |
| Connection diagnostics | Fixed safe metadata only; three bounded files, no raw bodies/paths/keys |
| Retained analysis service | Memory-only bounded metadata/results; compatibility analysis endpoints remain bounded and single-use; direct assistant tools use the approval mode |

## Approval and cancellation

Ask for approval requires Apply changes. Full access permits automatically
applying valid supported editor proposals, not arbitrary files, export,
credentials or recording settings. Visual access follows the same
Ask for approval / Full access mode, requested current-project media. Native checks remain the
same. Word sync runs locally through native approval (automatic in Full access);
other workflow suggestions open existing controls after a user click.
Generation, cloning references/consent, imports, export
destinations retain their existing review controls. Cleanup runs directly through
the assistant: local RNNoise/amplitude evidence produces normal, undoable timeline
proposals. It preserves speech margins, explicit holds and overlapping voice tracks.
Saved style presets can be listed, applied, saved or deleted through direct tools;
save/delete require an explicit request and the existing native permission mode.
Preset storage writes are confirmed separately from timeline proposals and are
not reversed by timeline Undo. Failed turns report already-completed preset writes.
Revocation takes effect in memory even if saving fails; save retry must
also repair the persisted mode. Cancellation cannot recall information already
sent or undo an already committed edit.

Removing an AI key does not disable manual recording, editing or export. Remote
Markdown images are not fetched automatically; external destinations remain
user-controlled and validated. Chat exports contain messages/activity, not model
credentials, approval mode, media or live Apply/Undo authority. Restored incomplete
responses remain incomplete and are never resumed automatically. Only bounded
conversation text is sent when the user sends a new model request; local storage
does not add a chat server, account sync or telemetry.

This describes current implementation. Live-provider, installed failure,
canary/privacy and hardware acceptance remain governed by the
[active release checklist](release-checklist.md), not certified by this document.
