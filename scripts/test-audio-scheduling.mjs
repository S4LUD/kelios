import {readEditorPreviewSources, readEditorPlaybackSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const preview = readEditorPreviewSources();
const playback = readEditorPlaybackSources();
const frameStart = preview.indexOf('let (media_timeline,timeline,holding,finished)=');
assert(frameStart >= 0, 'Inspect the current production clock-adoption path');
assert(preview.includes('if map.spans.is_empty()'), 'Projects without pauses must retain media-clock ownership');
assert(preview.includes('let media=(!inserted_transition).then(sync_editor_playhead_position).flatten()'));
const frame = preview.slice(frameStart, preview.indexOf('let camera_layout = session'));
assert.match(frame, /else\s*\{[\s\S]*sync_editor_preview_audio\(timeline, true, false\)/,
  'Audio scheduling must run every playback frame, not depend on video timeupdate or master selection');
assert(frame.includes('sync_editor_preview_audio(playback_duration, false, false)'));
assert(playback.indexOf('let was_active = audio.get_attribute("data-active")') < playback.indexOf('audio.set_attribute("data-active"'));
assert(playback.includes('if should_seek_preview_audio('));
assert(playback.includes('force_seek || !was_active || (!seeking && (current_time - desired_time).abs() > 0.2)'));
console.log('PASS: every playback frame schedules audio and clip re-entry restores its source position.');

// These wiring checks complement the Rust seek-gate and mixer behavior tests;
// they deliberately do not claim to measure desktop playback smoothness.
const audio=source('src/app/features/editor/playback/audio_sync.rs');
const master=audio.slice(audio.indexOf('fn editor_preview_master_audio'),audio.indexOf('fn editor_audio_timeline_seconds'));
assert(!master.includes('data-muted'),'Mute must not participate in master clock selection');
const mix=audio.slice(audio.indexOf('fn refresh_editor_preview_audio_mix'),audio.indexOf('fn preview_audio_gain'));
assert(!/\.set_current_time\(|\.pause\(|\.play\(|\.set_playback_rate\(/.test(mix),
  'Mix-only refresh must not change media timing or playback state');
for(const path of ['commands/mutation_queue.rs','commands/playback_edits.rs']) {
  const commands=source('src/app/features/editor/'+path);
  assert(commands.includes('refresh_editor_preview_audio_mix(timeline, playing())'));
  assert(!commands.includes('sync_editor_preview_audio(timeline, playing(), true)'),
    'Track mute must not force-seek every audio element');
}
const seeks=source('src/app/features/editor/preview/seek_sync.rs');
assert(seeks.includes('if should_seek_source(requested, playing(), editor_seek_pending(), media.seeking(),'));
assert(seeks.includes('requested && !seeking && (!playing || pending) && drift.abs() > 0.08'),
  'Only changed paused/explicit requests may seek; normal handoffs must keep their prepared frame');
console.log('PASS: mute-independent clock ownership, mix-only mute handlers and changed-request-only seeks.');
