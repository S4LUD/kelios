// Contract/wiring guards complement Rust edits, FFmpeg pixels and browser tests.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const schema=read('crates/kelios-project/src/schema/manifest.rs');
const operations=read('crates/kelios-project/src/schema/edit_operations.rs');
const edits=read('crates/kelios-project/src/edits.rs');
const links=read('crates/kelios-project/src/links.rs');
assert.match(schema,/serde\(default, skip_serializing_if = "Vec::is_empty"\)\]\s*pub linked_clips:/);
for(const operation of ['LinkClips','UnlinkClips']) assert(operations.includes(operation) && edits.includes(operation));
assert(operations.includes('DeleteSelection')&&edits.includes('self.delete_selection(&ids)?'));
assert(read('src/app/screens/editor_window.rs').includes('timeline_selection::use_selection('),'Selection must be owned by the editor, above both timeline and sibling context menus');
assert(!read('src/app/features/editor/editor_timeline.rs').includes('timeline_selection::use_selection('));
const actions=read('src/app/features/editor/selection/actions.rs');
assert(actions.includes('EditOperation::DeleteSelection {ids}')&&actions.includes('active.native_session_id()==owner.1'));
for(const path of ['timeline_tracks/clip_menu.rs','element_editor.rs'])assert(read('src/app/features/editor/'+path).includes('timeline_selection::SelectionActions'));
assert.match(read('src/app/features/editor/element_editor.rs'),/SelectionActions\s*\{target:target\.clone\(\),on_close:move \|_\|on_close\.call\(\(\)\)\}/,
  'The selection child must own its forwarding closure so prop memoization cannot retarget the parent close callback to a dropped child scope');
assert(!read('src/app/features/editor/element_editor.rs').includes('Option<EventHandler<()>>'),
  'Retained inspector/menu callbacks must remain present across capability changes; use explicit availability flags');
for(const invariant of ['validate_clip_links','prune_clip_links','sync_displaced_clip_links','linked_timing_edit']) assert(links.includes(invariant));
assert(edits.includes('let operation = self.linked_timing_edit(operation)'));
assert(edits.includes('edited.sync_displaced_clip_links(self)?'));
assert.match(read('crates/kelios-project/src/validation.rs'),/self.validate_clip_links\(\)\?/);
const selection=read('src/app/features/editor/timeline_selection.rs');
assert(selection.includes('EditOperation::LinkClips') && selection.includes('EditOperation::UnlinkClips'));
assert(selection.includes('previous_links') && selection.includes('expand_linked_ids(&next)'));
assert(read('src/app/features/editor/selection/gestures.rs').includes('selection_drag_preview'));
for(const path of ['timeline/toolbar.rs','timeline_tracks/clip_menu.rs','element_editor.rs']) {
  assert(read('src/app/features/editor/'+path).includes('timeline_selection::LinkControls'));
}
const transitions=read('crates/kelios-project/src/video_effect_scopes.rs');
assert(transitions.includes('matches!(asset.kind,AssetKind::Video|AssetKind::Image)'));
assert(read('assets/editor-transitions.js').includes("document.createElement(image?'img':'video')"));
const graph=read('crates/kelios-encode/src/export_graph/transitions.rs');
assert(graph.includes('[leadinggap]') && graph.includes('[gap{index}]'));
assert(read('src/app/features/editor/preview/playback_clock.rs').includes('last_main_membership'));
console.log('PASS: persisted Link/Unlink contract, authoritative linked edits, selection/menu wiring, mixed visual cut eligibility and gap-aware preview/export. Behavioral coverage runs separately.');
