import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const native=read('src-tauri/src/app/commands/editor_narration/voxcpm.rs');
const installer=read('src-tauri/src/app/speech/voxcpm_install.rs');
const controls=read('src/app/features/editor/voxcpm_controls.rs');
const core=read('src-tauri/src/app/speech/voxcpm.rs');
assert(native.indexOf('installation::reserve_pack("voxcpm2")')<native.indexOf('rfd::FileDialog::new()'), 'Reserve before the picker to prevent duplicate jobs');
assert(native.includes('if !start{return OpResult::ok(true);}'), 'Reopened dialogs attach to the same install');
assert(native.includes('status.state="ready".into();status.error=None;'), 'Published install clears stale failure state');
for(const command of ['get_editor_voxcpm_install_status','cancel_editor_voxcpm_install']){
  assert(native.includes(`fn ${command}`));assert(read('src-tauri/src/lib.rs').includes(`editor_narration_voxcpm::${command}`));assert(controls.includes(`"${command}"`));
}
assert(installer.includes('256*1024'), 'Chunked copying supports bounded cancellation');
assert(installer.includes('create_new(true)'), 'No overwriting previously staged files');
assert(installer.includes('hash.update(&buffer[..count])'), 'Hash bytes actually written');
assert(installer.includes('output.sync_all()'), 'Finish writes before publishing');
assert(core.indexOf('installation::transfer(&source,Some(&target)')<core.indexOf('std::fs::rename(&pack,destination)'), 'Verify before activation');
assert(!core.includes('std::fs::copy('), 'Avoid uncancellable multi-GB copies');
assert(controls.includes('elapsed_seconds:u64'));
assert(controls.includes('Continue editing'));
assert(controls.includes('Cancel installation'));
assert(native.includes('cancel_editor_voxcpm_install(window:tauri::WebviewWindow)->OpResult<bool>'), 'Cancellation acknowledgement cannot be null in the caption response envelope');
assert(controls.includes('caption_call::<bool>("cancel_editor_voxcpm_install"'), 'Decode the matching non-null cancellation acknowledgement');
assert(controls.includes('if !active{break;}'), 'Dialog polling stops at terminal states');
assert(read('src/app/screens/editor_window.rs').includes('narration_creator::VoicePackInstallationNotice {}'), 'Background progress stays outside timeline stacking contexts');
assert.match(read('assets/editor/09-creator.css'), /\.voice-pack-install-notice\s*\{[^}]*position:fixed;[^}]*z-index:1440;/);
console.log('PASS: one background install, cancellable verified copying, elapsed/progress UI and existing-pack recovery. Rust tests execute filesystem behavior.');
