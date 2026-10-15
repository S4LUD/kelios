# Generated voiceover deletion

The existing DeleteClip edit now retires an unused generated narration asset
after its final clip is removed. Caption-voice regeneration follows the same
rule for replaced clips. Shared clips and derived-audio source references keep
the asset alive. Imported audio and original recording stems are unchanged.

The Audio library also hides legacy unused narration assets immediately; no
filesystem mutation is required to display an old project. The next successful
edit removes those assets from the active manifest and records their owned file
paths in `retired_voice_files` in the same atomic save. Undo/Redo restores the
complete manifest, including assets. There is no new IPC command or caller-
supplied deletion path.

Native collection runs from the coordinated session refresh, at most once per
30 seconds per session. It only unlinks UUID-named `voice-*.wav` files directly
inside that project's authorized import folder. It does not recursively delete
directories. Before unlinking it checks current assets, both history stacks,
disk manifest, previous manifest/cache and temporary recovery copies. A pending
transaction or active export prevents collection. Corrupt/oversized recovery
documents, links, junctions and invalid paths fail closed. Locked files are
retried; cleanup failure cannot undo or fail a successful edit.

Retired-path tombstones are intentionally retained for retries. Disk reclamation
is deferred while any Undo/Redo or recovery snapshot still contains the asset;
there is no promise of immediate disk-space recovery after deleting a clip.
Physical cleanup is irreversible once those references expire. No imported
original or recording source is deleted by this mechanism.

Verification uses temporary projects only. No existing recording is cleaned up
by development/test commands.
