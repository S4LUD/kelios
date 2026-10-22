import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

const source = readFileSync(new URL('../src-tauri/src/app/windows/bubble_window.rs', import.meta.url), 'utf8');
const state = readFileSync(new URL('../src-tauri/src/app/core/state.rs', import.meta.url), 'utf8');
const show = source.slice(source.indexOf('fn show_bubble('), source.indexOf('fn hide_bubble('));
assert.match(state, /placement_corner: None/, 'First camera enable must still use the configured corner');
assert.match(show, /placement_corner\.as_deref\(\) != Some\(corner\)/, 'Only first show or a different requested corner may place the bubble');
assert.match(show, /if !reposition\s*\{\s*let _ = win\.show\(\);\s*return;/, 'Repeated show must return before resizing or positioning');
assert.ok(show.indexOf('if !reposition') < show.indexOf('win.set_position'), 'Dragged coordinates must survive re-show');
assert.match(show, /is_ok\(\)\s*\{\s*state\.3\.lock\(\)\.unwrap\(\)\.placement_corner = Some/, 'Failed placement must remain retryable');
const controls = source.slice(source.indexOf('fn set_bubble_controls_visible('), source.indexOf('fn hide_bubble_window('));
assert.match(controls, /apply_bubble_shape_dimensions\(&win, new_dimensions\)/, 'Control visibility must preserve the preview origin');
assert.doesNotMatch(controls, /apply_bubble_dimensions\(/, 'Control visibility must not recenter or clamp the camera');
console.log('Camera position regression checks passed');
