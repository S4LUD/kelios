import {readEditorPreviewSources, readEditorPlaybackSources} from './read-editor-panel-sources.mjs';
// Wiring guards supplement the Rust readiness tests, not desktop decoder QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const playback=readEditorPlaybackSources();
const start=playback.slice(playback.indexOf('fn restart_editor_preview('),playback.indexOf('fn clear_editor_preview_freeze('));
assert(start.indexOf('freeze_editor_preview_frame();')<start.indexOf('playhead.set(0.0)'),'Hold the last frame before resetting source/playhead');
assert(start.indexOf('data-replay-pending')<start.indexOf('playing.set(true)'),'Mark replay pending before allowing the playback clock to run');
assert.match(start,/ready_frames>=2/,'Do not release on metadata alone');
assert.match(start,/in_scope\(playing\.origin_scope\(\)/,'Replay work must survive the triggering toolbar being removed');
assert.match(start,/data-project-owner/,'A late replay cannot start a different project');
assert.match(start,/playhead\(\)\.abs\(\)>0\.001/,'A later user seek must cancel replay preparation');
assert.match(playback,/editor_replay_pending\(\)\s*\|\| media\.seeking\(\)\s*\|\| media\.ended\(\)/,'Do not release the held frame during replay or decoding');
assert.match(playback,/preview_replay_requested\(project_duration,\s*timeline_seconds,\s*playhead_seconds\(\)\)/);
const preview=readEditorPreviewSources();
assert.match(preview,/if editor_replay_pending\(\)\s*\{\s*last_frame_ms\s*=/,'Do not advance clocks over the old ended source');
const slots=read('src/app/features/editor/editor_video_slot.rs');
assert.match(slots,/onended: move \|_\| \{\s*if editor_has_timeline_pauses\(\)\{return;\}\s*if editor_replay_pending\(\)\{return;\}/,
  'Pause projects end on the output clock; other projects retain the replay guard');
assert.match(slots,/onseeked:[\s\S]*?&& !editor_replay_pending\(\)/);
console.log('PASS: replay holds presentation, gates clocks and stale callbacks, waits for decoded readiness, and honors project/seek cancellation. Desktop paint remains manual QA.');
