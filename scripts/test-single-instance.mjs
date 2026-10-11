// Source integration guard; not a substitute for multi-process desktop tests.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const native=read('src-tauri/src/lib.rs');
const start=native.slice(native.indexOf('pub fn run()'));
const plugin=start.indexOf('tauri_plugin_single_instance::init');
assert(plugin>=0 && plugin<start.indexOf('tauri_plugin_opener::init'));
assert(plugin<start.indexOf('.setup('),'single-instance detection precedes application setup');
const callback=start.slice(plugin,start.indexOf('builder\n        .plugin'));
assert(callback.includes('|app, _args, _cwd|'),'relaunch input must remain unused');
assert(callback.includes('run_on_main_thread'));
assert(callback.includes('!application_exit_requested()'));
assert(callback.includes('restore_primary_window(&existing)'));
for(const forbidden of ['set_main_workspace','set_size','set_window_capture_excluded','start_recording','eval('])
  assert(!callback.includes(forbidden),`relaunch must not mutate unrelated state: ${forbidden}`);
const restore=read('src-tauri/src/app/windows/splashscreen.rs').split('fn restore_primary_window')[1];
assert(restore.includes('STARTUP_COMPLETE')&&restore.includes('get_webview_window("splashscreen")'));
for(const operation of ['set_skip_taskbar(false)','unminimize()','show()','set_focus()'])
  assert(restore.includes(operation));
const manifest=read('src-tauri/Cargo.toml');
assert(manifest.includes('tauri-plugin-single-instance = "=2.4.1"'));
assert(!manifest.includes('features = ["semver"]'),'incompatible versions must not run concurrent sessions by default');
console.log('Single-instance integration guards passed: first plugin, UI-thread restore, startup/tray/minimized handling and no workspace/recording mutation. Multi-process runtime not tested.');
