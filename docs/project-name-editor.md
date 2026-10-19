# Centered project name editor

In the Editor, the application header displays the current project name and a
nearby pencil as one compact, centered button between branding and window
controls. Click either to reveal the text field and save/cancel controls. The
field receives focus and selects the name. Enter or the check mark saves;
Escape or Cancel restores the saved name. Clicking or focusing outside closes the
editor and discards an unconfirmed draft without stealing focus from the clicked
control. Internal Save/Cancel interactions are not dismissed. Focus/blur alone never rename files. Uncommitted drafts
survive background edits and reset when a different project/name is loaded.
Input composition is respected, and interacting with the field does not drag or
maximize the window. Long names truncate inside a bounded responsive field.

The existing local Tauri `rename_editor_project` command receives
`{ name: string, expectedRevision: { session_id: string, revision: string } }`.
It returns the existing `OpResult<EditorSession>` envelope. The native revision
check occurs under the editor coordinator, before any filesystem mutation.
Invalid/reserved names, collisions, active recording paths and running exports
are rejected. The field reports native errors through the editor's error toast
and keeps the draft for correction. Projects outside the Kelios recordings
directory retain the native restriction and cannot be renamed through this UI.

Playback pauses at its current position before renaming. The caller waits for
pending edits, then uses the latest revision of the same session. Stale project
requests/responses cannot retarget another project. Project directories are
renamed as a unit; combined recording filenames retain their extension and their
asset references are updated. Failed persistence attempts roll the move back.
History is rebound to the new path/name (and recording asset filename), preserving
undo/redo. Edits queued during the rename are rebound to the same renamed session.

Verification is offline: Rust tests execute draft save guards, background update
reconciliation, project ownership and history rebinding. Source-wiring checks
cover header placement, keyboard/IME guards, IPC ownership, export rejection,
queue serialization and rollback. Native/WASM compilation verifies integration.
Actual window drag, keyboard focus and filesystem rename in a packaged desktop
session still require manual verification; no user projects are changed by tests.
