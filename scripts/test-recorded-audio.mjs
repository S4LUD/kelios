import {readEditorCssSources} from './read-editor-css-sources.mjs';
import {readEditorTrackSources, readProjectSchemaSources} from './read-editor-panel-sources.mjs';
// Timeline wiring guards; no app launch or capture-device access.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const timeline = readEditorTrackSources();
const settings = source('src/app/features/editor/element_editor.rs');
assert(!timeline.includes('timeline-recorded-audio-controls'));
assert(!timeline.includes('TrackKind::Camera | TrackKind::Annotations | TrackKind::Microphone'));
assert(timeline.includes('let layer_audio = track.kind == TrackKind::Audio;'));
assert(timeline.includes('waveform_svg_path'));
assert(timeline.includes('element_editor::request_element_menu'));
assert(timeline.includes('element_editor::request_element_settings'));
assert(timeline.includes('waveform::mapped_waveform_path'),'Waveforms must use the same collapsed clock as their cards');
assert.match(readEditorCssSources(),/\.timeline-waveform\s*\{[^}]*inset:\s*3px 0;[^}]*width:\s*100%;/,
  'Horizontal waveform padding must not offset mapped peaks from the ruler');
assert(timeline.includes('timeline-recorded-audio-row'));
assert(timeline.includes('timeline-recorded-audio-clip'));
assert(!settings.includes('track.kind.is_editable_audio()'));
assert(settings.includes('editor_tools_panel::AudioClipControls'));
assert(!readProjectSchemaSources().includes('independent_audio_tracks'));
assert(readEditorCssSources().includes('height:32px; min-height:32px;'));
console.log('PASS: recorded microphone/system audio use compact view-only waveform rows.');
