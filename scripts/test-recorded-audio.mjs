// Timeline wiring guards; no app launch or capture-device access.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const timeline = source('src/app/features/editor/editor_timeline_tracks.rs');
const settings = source('src/app/features/editor/element_editor.rs');
assert(!timeline.includes('timeline-recorded-audio-controls'));
assert(!timeline.includes('TrackKind::Camera | TrackKind::Annotations | TrackKind::Microphone'));
assert(timeline.includes('let layer_audio = track.kind == TrackKind::Audio;'));
assert(timeline.includes('waveform_svg_path'));
assert(timeline.includes('element_editor::request_element_menu'));
assert(timeline.includes('actions.settings_open.set(true)'));
assert(timeline.includes('timeline-recorded-audio-row'));
assert(timeline.includes('timeline-recorded-audio-clip'));
assert(!settings.includes('track.kind.is_editable_audio()'));
assert(settings.includes('editor_tools_panel::AudioClipControls'));
assert(!source('crates/kelios-project/src/lib.rs').includes('independent_audio_tracks'));
assert(source('assets/editor.css').includes('height:32px; min-height:32px;'));
console.log('PASS: recorded microphone/system audio use compact view-only waveform rows.');
