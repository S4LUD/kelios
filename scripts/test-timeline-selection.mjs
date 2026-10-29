import {readEditorCssSources} from './read-editor-css-sources.mjs';
import {readEditorTrackSources, readEditorTimelineSources, readEditorSelectionSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const group = readEditorSelectionSources();
for (const path of ['editor_timeline_tracks.rs','caption_timeline.rs']) {
  const timeline = path==='editor_timeline_tracks.rs' ? readEditorTrackSources() : source('src/app/features/editor/'+path);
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
assert.match(group,/gesture_ids\(chosen,\s*id,\s*mode\)/);
assert.match(group,/expand_linked_ids\(&chosen\)/,'Persistent links must expand before arming a gesture');
assert.match(group,/if mode\s*!=\s*SelectionTransform::Move\s*\{\s*return Some\(vec!\[id.to_owned\(\)\]\);\s*\}/);
assert(group.includes('!d.committing && active.as_ref().is_none_or'));
assert(group.indexOf('active.project = result.project')<group.lastIndexOf('context.drag.set(None)'),'Keep pending timing until the saved project replaces the old project');
const backend = source('crates/kelios-project/src/selection.rs');
assert(backend.includes('TrackKind::Stickers | TrackKind::Audio'));
assert(backend.includes('ids.len() > 512'));
assert(backend.includes('selection_delta_bounds(ids, mode)?'));
const view = readEditorTimelineSources();
assert(view.includes('selection.ids.set(Vec::new())'));
assert.match(view,/selection_count\s*<=\s*1/);
assert(view.includes('timeline_selection::cancel()'));
assert(view.includes('timeline_selection::trim_readout()'));
assert(view.includes('timeline-trim-time'));
assert(view.includes('timeline-trim-label'));
assert.equal((view.match(/trim_edge:trim_readout\.map\(\|\(_,edge,_\)\|edge\)/g)??[]).length,2,'The same resize edge must reach media/audio lanes and caption lanes');
for(const file of ['editor_timeline_tracks.rs','caption_timeline.rs']) {
  const lanes=file==='editor_timeline_tracks.rs' ? readEditorTrackSources() : source('src/app/features/editor/'+file);
  assert(lanes.includes('if let Some(edge)=trim_edge'));
  assert(lanes.includes('class:"timeline-trim-guide"'));
}
assert.match(group,/id\s*==\s*&drag.anchor/,'Group resize feedback must use the grabbed clip, not an arbitrary selected clip');
assert(!group.split('pub(super) fn trim_readout()')[1].split('pub(super) fn cancel()')[0].includes('context.snapping'),'Live edge time must not depend on magnet snapping');
const css=readEditorCssSources();
const selection=css.match(/\.timeline-clip\.selected\s*\{([^}]+)\}/)?.[1];
assert(selection&&!/border(?:-width)?:|padding:|margin:|(?:min-|max-)?(?:width|height):/.test(selection),
  'Selecting a clip must not change its box dimensions or spacing');
const markerLayer=Number(css.match(/button\.timeline-transition-marker\s*\{[^}]*z-index:\s*(\d+);/)?.[1]);
const selectionLayer=Number(selection.match(/z-index:\s*(\d+);/)?.[1]);
const playheadLayer=Number(css.match(/\.timeline-playhead-segment\s*\{[^}]*z-index:\s*(\d+);/)?.[1]);
assert(selectionLayer>markerLayer && selectionLayer<playheadLayer,
  'The entire selected clip must paint above transition buttons but below the playhead');
assert(css.indexOf('.timeline-clip.selected {')>css.indexOf('.timeline-clip.dragging {'),
  'Dragging a selected clip must retain its higher stacking level');
const outline=css.match(/\.timeline-clip\.selected::after\s*\{([^}]+)\}/)?.[1];
assert(outline,'All selectable clip kinds share one selection overlay');
assert.match(outline,/position:absolute;/);assert.match(outline,/border:2px solid #fff;/);
assert.match(outline,/pointer-events:none;/);assert.match(outline,/z-index:3;/);
assert.match(outline,/var\(--clip-selection-end\).*var\(--clip-selection-start\)/,'Selection must respect existing cut gaps');
assert.match(css,/\.timeline-clip\.cut-before\s*\{[^}]*--clip-selection-start:2px;/);
assert.match(css,/\.timeline-clip\.cut-after\s*\{[^}]*--clip-selection-end:2px;/);
assert.match(css,/\.timeline-clip\.selected:is\(\.muted,\.dragging\)\s*\{\s*opacity:1;/,
  'Mute and drag states must not fade the white selection frame');
const handle=css.match(/\.timeline-clip-resize-handle::after\s*\{([^}]+)\}/)?.[1];
assert.match(handle,/width:\s*4px;/);assert.match(handle,/background:\s*#fff;/);assert.match(handle,/opacity:\s*1;/);
assert.match(css,/\.timeline-clip-resize-handle\s*\{[^}]*z-index:\s*4;[^}]*width:\s*10px;/,
  'Thicker visual handles retain their original hit area and stay above the frame');
assert(css.includes('.timeline-track-row ~ .timeline-track-row .timeline-lane'),'Track separators must survive intervening context-menu siblings');
assert(!css.includes('.timeline-track-row + .timeline-track-row .timeline-lane'),'An adjacent-sibling divider disappears when the main-video menu opens');
assert.match(css,/--timeline-track-height:\s*52px/);
assert.match(css,/\.timeline-track-row\s*\{[^}]*height:\s*var\(--timeline-track-height\);[^}]*min-height:\s*var\(--timeline-track-height\);/);
assert.match(css,/\.timeline-recorded-audio-row\s*\{[^}]*height:\s*32px;[^}]*min-height:\s*32px;/);
assert.match(css,/\.timeline-track-row ~ \.timeline-track-row \.timeline-lane\s*\{\s*border-top:\s*0;/,'Clipped lane borders must not break the playhead at track boundaries');
assert.match(css,/\.timeline-track-row ~ \.timeline-track-row \.timeline-lane::before\s*\{[^}]*z-index:0;/,'Dividers must paint below the playhead');
assert.match(css,/\.timeline-playhead-segment\s*\{[^}]*z-index:\s*80;/,'Playhead must remain above clips, drop previews and snap/trim guides');
console.log('PASS: Ctrl-selection, shared group move/resize, previews, cancel, revision-safe atomic save and bounded independent-track edits are connected.');
