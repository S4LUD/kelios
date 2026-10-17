import {readNativeImportSources} from './read-editor-panel-sources.mjs';
// Source/config regression guards; native dimensions still need desktop QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL(path,import.meta.url),'utf8');
const config=JSON.parse(read('../src-tauri/tauri.conf.json'));
const main=config.app.windows.find(window=>window.label==='main');
assert.equal(main.width,500);assert.equal(main.height,640);
assert.equal(main.minWidth,main.maxWidth);assert.equal(main.minHeight,main.maxHeight);
assert.equal(main.minWidth,500);assert.equal(main.minHeight,640);
const native=read('../src-tauri/src/app/commands/workspace.rs');
assert(native.includes('const COMPACT_WORKSPACE_WIDTH: f64 = 500.0'));
assert(native.includes('const COMPACT_WORKSPACE_HEIGHT: f64 = 640.0'));
assert(!native.includes('recorder_size'),'never restore recorder dimensions from captured editor bounds');
assert(native.includes('if editor && was_editor'),'same-mode fast path must not skip compact enforcement');
assert(native.includes('set_max_size(None'),'editor entry must release compact limits');
const app=read('../src/app.rs');
assert(app.includes('"set_main_workspace"'),'initial/hot-reloaded UI must reconcile native bounds');
assert(app.includes('if latest!=editor'),'late workspace replies must reconcile to the current route');
console.log('Workspace size guards passed: fixed 500×640 logical compact bounds, editor limits released, hot-reload reconciliation.');
// Native debug authority must unlock dev navigation without granting release
// overrides or exposing files currently being written by the capture engine.
assert(app.includes('DevRecordingAccessLoader { access: dev_recording_access }'));
assert(app.includes('recording && !dev_recording_access()'));
const access=read('../src-tauri/src/app/support/recording_access.rs');
assert(access.includes('!cfg!(debug_assertions)'));
assert(access.includes('normalize_recording_path'));
assert(access.includes('This recording is still being captured or saved'));
const recording=read('../src-tauri/src/app/commands/recording.rs')+read('../src-tauri/src/app/commands/recording/finalization.rs');
assert(recording.includes('toggles: ToggleSource::None'),'app recordings must not register global zoom shortcuts');
assert(!recording.includes('ToggleSource::Hotkeys'),'legacy function-key zoom bindings must stay disabled in the app');
assert(recording.includes('reserve_recording_storage'));
assert.equal(recording.split('finish_recording_storage()').length-1,2,'stop and discard retain output protection through finalization');
assert(recording.includes('if !preserve_editor'),'finishing a dev recording must not replace an open editor');
for(const file of ['editor_loading','editor_mutation','editor_export','editor_import'])
  assert((file==='editor_import' ? readNativeImportSources() : read('../src-tauri/src/app/commands/'+file+'.rs')).includes('protect_active_recording_path'));
console.log('Dev recording access guards passed: native debug gate, active-output protection, preserved editor and unchanged release restrictions.');
