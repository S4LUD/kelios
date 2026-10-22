// License-free export regression contract. Rendering is covered by Rust/FFmpeg tests.
import assert from 'node:assert/strict';
import {readFileSync,existsSync,readdirSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const native=read('src-tauri/src/app/commands/editor_export.rs');
const encode=read('crates/kelios-encode/src/editor_export.rs');
const policy=read('src-tauri/src/app/feature_policy.rs');
for(const field of ['high_export','source_export','smart_zoom','advanced_cursor','advanced_camera','ai_editing'])
  assert.match(policy,new RegExp(field+': true'));
assert.match(policy,/pub fn require[^\n]*Ok\(\(\)\)/);
assert.match(native,/Quality::FreeStandard => Quality::Standard/);
assert.doesNotMatch(encode,/EXPORT_WATERMARK_SVG|kelios-export-watermark\.png|branded_output|free_output_dimensions/);
assert.match(encode,/quality != EditorExportQuality::Original/,'Source quality retains lossless copy when valid');
assert.match(native,/assert_eq!\(project, original\)/,'Legacy export options must preserve effects');
for (const file of ['src/app/components/pro_features.rs','src/app/components/license_settings.rs','src-tauri/src/app/licensing/mod.rs'])
  assert.equal(existsSync(new URL('../'+file,import.meta.url)),false,file+' must be retired');
function sources(path) {
  return readdirSync(new URL('../'+path,import.meta.url),{withFileTypes:true}).flatMap(entry=>
    entry.isDirectory()?sources(path+'/'+entry.name):entry.name.endsWith('.rs')?[path+'/'+entry.name]:[]);
}
for (const path of sources('src')) assert.doesNotMatch(read(path),/request_pro|pro_ui\(|editor-pro-badge|"Activate Pro"|"License key"/,path);
const root=read('src-tauri/src/lib.rs');
assert.doesNotMatch(root,/get_license_features|get_license_status|update_license|licensing::Service/);
assert.match(read('src-tauri/src/app/commands/feedback.rs'),/feedback_identity::Service/);
assert.doesNotMatch(read('kelios-homepage/src/App.tsx'),/requires? Pro|Activate Pro/);
console.log('PASS: all local capabilities enabled; no activation, Pro UI, export watermark or effect downgrades; feedback independent.');
