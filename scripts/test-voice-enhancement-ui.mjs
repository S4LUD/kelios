import {readEditorCssSources} from './read-editor-css-sources.mjs';
// Presentation/wiring regression checks; no app launch or audio processing.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const ui = source('src/app/features/editor/voice_enhancement.rs');
const css = readEditorCssSources();
assert(ui.includes('Audio to enhance'));
assert(ui.includes('Clean up + balance volume'));
assert(ui.includes('voice-enhancement-options'));
assert(ui.includes('Preview enhanced voice'));
assert(ui.includes('SettingsSelect'));
assert(ui.includes('"processed","Enhanced"'));
assert(ui.includes('apply_editor_voice'));
assert(ui.includes('cancel_editor_voice'));
assert(css.includes('.creator-voice-panel .picker-wrap { width:100%; max-width:none; }'));
assert(!ui.includes('Create voiceover'));
console.log('PASS: voice enhancement uses full-width shared controls, concise copy, advanced model options and existing preview/apply actions.');
