// Native IPC/UI wiring guards. Rust/FFmpeg tests qualify timing and WAV samples.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const clip=read('src/app/features/editor/timeline_tracks/clip_view.rs');
const drag=read('src/app/features/editor/timeline_tracks/clip_drag.rs');
assert(clip.includes('(resizable_element || layer_audio || resizable_image) && selected'));
assert(clip.includes('ripple: resizable_image && ripple_drag'));
assert(drag.includes('(raw_ticks/f64::from(ticks_per_second.max(1))).max(duration_seconds)'), 'Still images must extend past the old project end');
const native=read('src-tauri/src/app/commands/editor_narration/export.rs');
for(const required of ['editor_proposal_caller_allowed','expected_revision.require_current','asset.generated','editor_scoped_path','export_destination','NamedTempFile::new_in','staged.persist','ExportReservation::claim']) assert(native.includes(required),required);
assert(native.includes('canceled:true,destination:None'));
assert(native.includes('target.starts_with(root)'));
assert(read('src-tauri/src/lib.rs').includes('editor_narration_export::export_editor_voice_clip'));
const editor=read('src/app/features/editor/element_editor.rs');
assert(editor.includes('export_voice_clip(export_clip_id.clone(),session,error)'), 'Export the clicked clip, not a later selection');
assert(editor.includes('"Export voiceover…"'));
assert(read('src/app/features/editor/timeline_tracks/clip_menu.rs').includes('"Export voiceover…"'));
console.log('PASS: image duration handles, beyond-end extension, owner-scoped generated voice export, picker cancel and atomic destination wiring. Desktop gestures/dialog not covered.');
