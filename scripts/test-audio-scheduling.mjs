import {readEditorPreviewSources, readEditorPlaybackSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const preview = readEditorPreviewSources();
const playback = readEditorPlaybackSources();
const frame = preview.slice(preview.indexOf('let timeline = (!inserted_transition)'), preview.indexOf('let camera_layout = session'));
assert.match(frame, /else\s*\{[\s\S]*sync_editor_preview_audio\(timeline, true, false\)/,
  'Audio scheduling must run every playback frame, not depend on video timeupdate or master selection');
assert(frame.includes('sync_editor_preview_audio(playback_duration, false, false)'));
assert(playback.indexOf('let was_active = audio.get_attribute("data-active")') < playback.indexOf('audio.set_attribute("data-active"'));
assert(playback.includes('if should_seek_preview_audio('));
assert(playback.includes('force_seek || !was_active || (!seeking && (current_time - desired_time).abs() > 0.2)'));
console.log('PASS: every playback frame schedules audio and clip re-entry restores its source position.');
