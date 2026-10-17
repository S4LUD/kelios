import {readEditorPanelSources} from './read-editor-panel-sources.mjs';
// Offline connection guards; Rust tests exercise manifest and real temp-file behavior.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const shared=read('crates/kelios-project/src/creator_captions.rs');
assert.match(shared,/pub fn retire_unused_voiceovers/);
assert.match(shared,/Self::is_generated_voiceover\(a\) && !self.asset_is_in_use\(&a.id\)/);
assert.match(read('crates/kelios-project/src/edits.rs'),/edited.retire_unused_voiceovers\(\)/);
assert.match(shared,/candidate.retire_unused_voiceovers\(\)/);
assert.match(readEditorPanelSources(),/!ProjectManifest::is_generated_voiceover\(asset\)\s*\|\|\s*active.project.asset_is_in_use\(&asset.id\)/);
const gc=read('src-tauri/src/app/commands/editor_voice_cleanup.rs');
for(const guard of ['history.undo.iter().chain(&history.redo)','with_extension("previous.json")','starts_with("pending-")','editor_scoped_path(&root,relative,false)','canonical.parent()!=Some(imports.as_path())','editor_is_link(&metadata)','export_running','Duration::from_secs(30)']) assert(gc.includes(guard),guard);
assert(!gc.includes('remove_dir_all'));
assert.match(read('src-tauri/src/app/commands/editor_mutation.rs'),/cleanup_retired_editor_voices\(\s*&app,\s*&state,\s*session\s*\)/);
console.log('PASS: last-reference voice retirement, legacy library filtering and Undo/recovery/export-safe cleanup wiring. Actual deletion is covered by native temporary-file tests.');
