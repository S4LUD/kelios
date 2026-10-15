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
assert(group.includes('gesture_ids(context.ids.peek().clone(),id,mode)'));
assert(group.includes('if mode!=SelectionTransform::Move {return Some(vec![id.to_owned()]);}'));
assert(group.includes('!d.committing && active.as_ref().is_none_or'));
assert(group.indexOf('active.project = result.project')<group.lastIndexOf('context.drag.set(None)'),'Keep pending timing until the saved project replaces the old project');
const backend = source('crates/kelios-project/src/selection.rs');
assert(backend.includes('TrackKind::Stickers | TrackKind::Audio'));
assert(backend.includes('ids.len() > 512'));
assert(backend.includes('selection_delta_bounds(ids, mode)?'));
const view = source('src/app/features/editor/editor_timeline.rs');
assert(view.includes('selection.ids.set(Vec::new())'));
assert(view.includes('selection_count<=1'));
assert(view.includes('timeline_selection::cancel()'));
assert(view.includes('timeline_selection::trim_readout()'));
assert(view.includes('timeline-trim-time'));
assert(view.includes('timeline-trim-label'));
assert.equal((view.match(/trim_edge:trim_readout\.map\(\|\(_,edge,_\)\|edge\)/g)??[]).length,2,'The same resize edge must reach media/audio lanes and caption lanes');
for(const file of ['editor_timeline_tracks.rs','caption_timeline.rs']) {
  const lanes=source('src/app/features/editor/'+file);
  assert(lanes.includes('if let Some(edge)=trim_edge'));
  assert(lanes.includes('class:"timeline-trim-guide"'));
}
assert(group.includes('id==&drag.anchor'),'Group resize feedback must use the grabbed clip, not an arbitrary selected clip');
assert(!group.split('pub(super) fn trim_readout()')[1].split('pub(super) fn cancel()')[0].includes('context.snapping'),'Live edge time must not depend on magnet snapping');
const css=source('assets/editor.css');
assert(css.includes('.timeline-track-row ~ .timeline-track-row .timeline-lane'),'Track separators must survive intervening context-menu siblings');
assert(!css.includes('.timeline-track-row + .timeline-track-row .timeline-lane'),'An adjacent-sibling divider disappears when the main-video menu opens');
assert.match(css,/\.timeline-track-row\s*\{[^}]*height:\s*56px;[^}]*min-height:\s*56px;/);
assert.match(css,/\.timeline-recorded-audio-row\s*\{[^}]*height:\s*32px;[^}]*min-height:\s*32px;/);
console.log('PASS: Ctrl-selection, shared group move/resize, previews, cancel, revision-safe atomic save and bounded independent-track edits are connected.');
