# Assistant: supported scope and recovery

## What you can ask

Ask for explicit changes: speed up the video, trim a section, adjust its look,
change the canvas, set volume, add a title or caption, or adjust recorded
camera, zoom and drawings. Only supported tools and media already registered
in this project are available. The executable list is in
`AI_TOOL_CAPABILITIES.md`; this describes implementation, not certification
that every model will reliably use every tool.

The Assistant does not watch or listen to your video in ordinary chat. It
receives your message and bounded project structure, not the recording,
transcript, private notes, clipboard, file paths or API key. Automatic captions,
mistake detection, pause cleanup, loudness balancing, music ducking and clip
transitions are not available. Importing a subtitle file is a separate manual
editor action. There is no Analyze button or automatic media upload.

## Applying changes

Ask for approval shows a proposal with Preview, Apply changes and Discard.
Full access applies valid supported changes automatically. It is not access
to your computer, arbitrary files, recording settings or export. Both modes
use the same native validation and grouped Undo. Changing the mode does not
authorize a previously sent request retroactively.

Original media remains unchanged. Undo/Redo belongs to the current editor
session; it is not persistent chat or undo history after restarting.

## Model setup and privacy

Choose OpenAI or Claude, enter the HTTPS endpoint, model ID and API key for
your provider. Compatible services use the corresponding API format; support
for that format does not guarantee model tool calling, vision, or reasoning.
Keys are stored using Windows Credential Manager, not project files. Requests
and readable responses are processed by the chosen provider; its charges and
retention policies apply. There is no automatic model/provider fallback.
Conversation history is bounded and memory-only, not saved chats. Provider
reasoning summaries may be shown when supplied; private internal reasoning
is not exposed.

## If a request fails

- Connection/key/model error: check the selected profile and endpoint. Do not
  paste your key into chat or screenshots. Retry deliberately; no endless
  automatic retries or duplicate edits are intended.
- Unsupported or malformed tool call: any received prose stays visible, but
  it does not prove an edit happened. Try a clear supported instruction or a
  model with tool calling. No partial tool batch is applied.
- Project changed while waiting: send a new request against the current
  project. An old proposal cannot bypass revision checks.
- Cancel or switch project: late responses have no authority to commit edits.
  Cancel cannot recall text already sent to the provider.
- Automatic Apply fails: inspect the retained proposal and safe error. It
  must not silently apply a partial result or retry a commit.
- Playback/drawings issue: test at 1x and after changing speed, reopen the
  project, and report the build and reproduction steps. Do not delete source
  media or transaction records as a recovery step.

Manual editing, playback, saving and export do not require an AI key. Export
is a separate user action. Source resolution preserves dimensions, not a
guarantee of bit-identical output; edited video generally needs encoding.

## Qualification status

Local Windows automation: 380 workspace tests and ten offline suites passed;
FFmpeg provenance/distribution guards passed separately. Three default-suite
ignores are documented; both large-resource fixtures passed explicitly.
Isolated QA install/startup/restart/navigation/uninstall passed at 96 DPI.
These are not real-provider or full native-preview/device acceptance.

No production model has completed Phase 6 qualification. Live tests were
declined. Chat history is memory-only and Undo/Redo is session-only. Remaining
manual tests and the deferred FFmpeg distribution gate are in the
[active checklist](AI_EDITING_PRODUCTION_PLAN.md). Raw execution reports were
removed during documentation cleanup; automated suites can be rerun to capture
fresh release-candidate evidence.
