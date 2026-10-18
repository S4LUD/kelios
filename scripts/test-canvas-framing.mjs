// Source-wiring guards complement executable Rust geometry and FFmpeg pixel tests.
// No desktop launch, browser automation, or user media.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const preview=read('src/app/features/editor/editor_preview.rs');
const layout=read('src/app/features/editor/playback/layout.rs');
const controls=read('src/app/features/editor/canvas_framing.rs');
const css=read('assets/editor/06-preview.css');
for(const attribute of ['data-canvas-fit','data-canvas-position-x','data-canvas-position-y']) {
  assert(preview.includes(attribute));assert(layout.includes(attribute));assert(controls.includes(attribute));
}
assert(preview.includes('id:"editor-preview-viewport"'));
assert.match(css,/\.editor-preview-viewport \{[^}]*position:absolute;[^}]*overflow:hidden;/,
  'A separate padded viewport clips excess content without clipping the background');
assert(layout.includes('settings.placement((video_aspect,1.0),(canvas_width,canvas_height))'));
assert(layout.includes('placement.left-padding'));assert(layout.includes('placement.top-padding'));
const draft=controls.slice(controls.indexOf('fn preview('),controls.indexOf('#[component]'));
assert(!/set_current_time|seek_editor|\.pause\(|\.play\(/.test(draft),'Framing drafts must not seek or pause playback');
assert(draft.includes('native-editor-active'));
assert(draft.includes('data-canvas-background'),'Restore the native guard correctly after Fit, failed edits or unmount');
assert(preview.includes('has_ambient || project.output_canvas.framing.fit==kelios_project::CanvasFit::Fill'),
  'Fill must use the clipped WebView renderer, not an unclipped native surface');
assert(controls.includes('SetCanvasFraming'));assert(controls.includes('Center video'));
const graph=read('crates/kelios-encode/src/editor_export_graph.rs');
assert(graph.indexOf('canvas::append_canvas_output')>graph.indexOf('ass=filename=captions.ass'),
  'The same composed source, including overlays, is framed in preview and export');
const output=read('crates/kelios-encode/src/export_graph/canvas.rs');
assert(output.includes('CanvasFit::Fill'));assert(output.includes('canvas.content_bounds(cw,ch)'));
assert(output.includes('crop={bw}:{bh}:{x}:{y}:exact=1'));
assert(output.includes('prepare_pattern_background'));
assert(read('crates/kelios-encode/src/editor_export.rs').includes('project.output_canvas.framing.fit != kelios_project::CanvasFit::Fit'),
  'Fill cannot bypass composition through the original-video stream-copy path');
console.log('PASS: persisted Fit/Fill, padded crop viewport, positions, native handoff guard, no playback mutations and shared export composition.');
