# Linked timeline sections and gaps

Ctrl-click media, audio and caption clips, then choose **Link** from a clip's
right-click menu or the timeline's link button. Selecting any member selects the
saved group. Drag it to move the group while preserving each member's offset.
Choose **Unlink** to separate the group. Links persist through save/reopen and
participate in the existing atomic edit, autosave, revision and undo/redo flow.

Right-clicking any member of a multiple selection opens **Selection actions**:
Link, Unlink when applicable, and Delete. Single-clip settings, speed, voiceover
and export actions are shown only for a single selection. Media, audio, element
and caption menus share the editor-owned selection. Delete removes the full
selection in one undoable edit; the timeline trash button uses the same batch
operation. Unselected clips retain their positions, including gaps.

The batch delete contract is `delete_selection` with `ids: string[]`. The model
validates the full selection, expands persistent links, and removes selected
clips/captions on one candidate before publishing it. Recording-owned sidecars
are reconciled and links/caption timing caches are pruned through the existing
edit pipeline. Invalid or stale IDs reject the entire operation. No original
source file is deleted by this timeline action.

Dragging an edge resizes the linked members by the same amount. Source audio and
video cannot extend past their retained source availability; a still image can
hold longer. Resizing a section containing one main-media clip shifts later main
clips and their linked companions together, preserving existing gaps. Independent
unlinked lanes keep their timing. Invalid source ranges, negative times and lane
collisions reject the whole change. Caption timing entered in the inspector also
respects links. Unlink before independently retiming a member.

A move into free space uses its requested timeline position, preserving leading
and internal gaps. Dropping unlinked main footage onto occupied footage retains
the existing reorder gesture. The explicit close-gaps/stitch action remains
available. Normal playback shows the canvas background in a gap, keeps unrelated
audio and overlays on their own clocks, and resumes footage at its next start.
Export writes those blank intervals rather than concatenating them away.

Adjacent imported images, videos and mixed image/video pairs on the main video
track support the transition picker. A gap is not a cut: moving clips apart
removes an outgoing transition that no longer has an adjacent neighbor. Static
images use image decoding in preview and the existing image input path in export.

## Saved edit contract

Schema 31 adds `linked_clips: string[][]`, omitted when empty. Each disjoint group
contains 2–512 existing selectable IDs; captions use `caption-segment:<segment-id>`.
Unknown, duplicate and multiply grouped IDs fail validation. Schemas 2–30 migrate
in memory, with no links by default. The original input file is not rewritten by
decode. Recording-free imported footage is not assigned a legacy capture clock.

The existing local edit command accepts `link_clips` and `unlink_clips`, each with
`ids: string[]`. Linking merges touching groups; unlinking any member dissolves
its group. Moves, trims and selection transforms expand saved links on the
authoritative model. Deleted members are pruned, and groups with fewer than two
remaining members are removed. Original assets remain unchanged.

## Verification

Project tests cover persistence/migration, merging/unlinking/deletion, clip and
caption moves, resize ripple across linked sections, source bounds and rollback,
image/video cut eligibility, and preserved gaps. Encoder tests decode actual
exported frames to check image blending and blank intervals with continuous audio.

`node scripts/test-transition-preview.mjs` covers mixed image/video compositor
behavior. Optional Edge/Playwright checks are
`node scripts/test-image-transition-render.mjs` for real preview pixels and
`node scripts/test-empty-project-opening.mjs <built-web-public-directory>` for
full WASM opening plus real selection/menu/Link/Unlink interactions. The latter
uses in-memory native command responses, not a live desktop persistence backend.
It also repeats right-click Link/Unlink from footage, audio and captions while
selection collapse replaces the animated menu. Forwarded close callbacks have
separate component ownership to avoid retargeting a parent callback into an
unmounted child during Dioxus prop memoization.
Inspector/menu callbacks remain present; explicit capability flags control the
available actions. This avoids an optional callback retaining a dropped props
owner when the retained menu changes between linked, unlinked and single-clip
actions.
