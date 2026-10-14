import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const group = source('src/app/features/editor/timeline_selection.rs');
for (const path of ['editor_timeline_tracks.rs','caption_timeline.rs']) {
  const timeline = source('src/app/features/editor/'+path);
  assert(timeline.includes('timeline_selection::arm('));
  assert(timeline.includes('timeline_selection::move_pointer(&event)'));
  assert(timeline.includes('timeline_selection::finish(&event,true)'));
  assert(timeline.includes('timeline_selection::finish(&event,false)'));
  assert(timeline.includes('timeline_selection::preview('));
  assert(timeline.includes('timeline_selection::selected('));
  assert(timeline.includes('event.modifiers().ctrl()'));
}
assert(group.includes('expectedRevision'));
assert(group.includes('current.project!=drag.project'));
assert(group.includes('wait_for_editor_edits().await'));
assert(group.replace(/\s+/g,'').includes('context.drag.set(ifsave'));
assert(group.includes('!event.modifiers().alt()'));
const backend = source('crates/kelios-project/src/selection.rs');
assert(backend.includes('TrackKind::Stickers | TrackKind::Audio'));
assert(backend.includes('ids.len() > 512'));
assert(backend.includes('selection_delta_bounds(ids, mode)?'));
const view = source('src/app/features/editor/editor_timeline.rs');
assert(view.includes('selection.ids.set(Vec::new())'));
assert(view.includes('selection_count<=1'));
assert(view.includes('timeline_selection::cancel()'));
console.log('PASS: Ctrl-selection, shared group move/resize, previews, cancel, revision-safe atomic save and bounded independent-track edits are connected.');
