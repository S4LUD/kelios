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
