# Phase 1 — new-release desktop acceptance

Status: **passed — user-verified new-release desktop acceptance**, confirmed
October 9, 2026 (Asia/Manila). The user reported all listed checks working and
requested checking off the remaining items. No independent agent desktop
verification or additional hardware/fixture details are claimed.

Use the newly built Windows release, not the old tested release or dev build.
Test with a disposable project/copy; retain original recordings. Record the
artifact/version tested and confirm pass/fail for these scenarios.

- [x] Open a recording; play, seek, change whole-track speed, and adjust Canvas or
   enhancements. Only the selected setting changes; playback/other controls do
   not unexpectedly reset or disable.
- [x] Import video/audio/image media, then place it on the timeline. Undo/Redo and
   reopen retain correct assets, sound and timing.
- [x] Add a text element, change its text, Undo, then Redo. Both text versions render
   correctly and no source media is modified.
- [x] Import SRT/VTT, correct a caption, and Undo/Redo. Changes persist on reopen.
- [x] While an import dialog is open, if other editing/navigation is possible,
   change/switch the project and then finish selection. The old request must not
   overwrite the changed/new project; a stale-request message is expected.
- [x] Switch away and reopen the same project while edits are pending. An old
   queued edit must not land in the new session. Normal subsequent edits work.
- [x] Rename the project, return to Projects, reopen, then export. The source and
   references remain valid; export does not generate transaction folders beside
   the exported video.
- [x] Close/restart the app and reopen edited projects. No blank editor, dead
   buttons, unexpected warnings, or missing generated assets.

For each failure include the action sequence and screenshot/error text. For a
pass, explicitly confirm this new release and the scenarios tested. The backend
transaction/receipt/crash cases are covered separately by automated tests; no
assistant chat/Apply controls are expected until the later UI phase.

Packaged build succeeded. Use
`target/release/bundle/nsis/kelios_0.1.0_x64-setup.exe` or
`target/release/bundle/msi/kelios_0.1.0_x64_en-US.msi`.
Build evidence is in `AI_ACCEPTANCE_RESULTS.md`; build success alone is not a
passing desktop result.
