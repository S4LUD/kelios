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
assert(layout.includes('let content_padding=if reels {0.0}else{padding}'));
assert(layout.includes('placement.left-content_padding'));assert(layout.includes('placement.top-content_padding'));
assert(layout.includes('settings.placement((video_aspect,1.0),(available_width,available_height))'));
const draft=controls.slice(controls.indexOf('fn preview('),controls.indexOf('#[component]'));
assert(!/set_current_time|seek_editor|\.pause\(|\.play\(/.test(draft),'Framing drafts must not seek or pause playback');
assert(draft.includes('native-editor-active'));
assert(draft.includes('data-canvas-background'),'Restore the native guard correctly after Fit, failed edits or unmount');
assert(preview.includes('has_ambient || effective_canvas.framing.fit==kelios_project::CanvasFit::Fill')
  &&preview.includes('let effective_canvas=project.output_canvas.effective()'),
  'Fill must use the clipped WebView renderer, not an unclipped native surface');
assert(controls.includes('SetCanvasFraming'));assert(controls.includes('Center video'));
assert(draft.includes('data-reels-layout'), 'Unmounted Standard controls cannot overwrite the Reels renderer');
assert(preview.includes('AmbientPreview {settings:effective_canvas.ambient'), 'Reels does not render a hidden background runtime');
const reels=read('src/app/features/editor/canvas_reels.rs');
assert(reels.includes('class:"canvas-reels-options"'));
assert.match(css,/\.canvas-reels-options \{[^}]*grid-template-columns:repeat\(3,minmax\(0,1fr\)\)/,
  'Portrait choices must stay in one dedicated three-card row, not the two-column Fit/Fill group');
assert(reels.includes('id:"editor-preview-camera"'));
assert(!/requestAnimationFrame|setInterval|setTimeout/.test(reels), 'Reels uses existing camera playback timing');
for(const attribute of ['data-reels-layout','data-reels-camera-active']) {
  assert(preview.includes(attribute)&&layout.includes(attribute));
}
const graph=read('crates/kelios-encode/src/editor_export_graph.rs');
assert(graph.indexOf('canvas::append_canvas_output')<graph.indexOf('ass=filename=captions.ass'),
  'Captions must be applied after canvas crop, padding and Reels composition');
assert.match(graph,/\(canvas_width, canvas_height\),\s*generated_assets/, 'Caption coordinates use final canvas dimensions');
const output=read('crates/kelios-encode/src/export_graph/canvas.rs');
assert(output.includes('CanvasFit::Fill'));assert(output.includes('canvas.content_bounds(cw,ch)'));
assert(output.includes('crop={bw}:{bh}:{x}:{y}:exact=1'));
assert(output.includes('prepare_pattern_background'));
assert(read('crates/kelios-encode/src/editor_export.rs').includes('project.output_canvas.framing.fit != kelios_project::CanvasFit::Fit'),
  'Fill cannot bypass composition through the original-video stream-copy path');
console.log('PASS: persisted Fit/Fill, padded crop viewport, positions, native handoff guard, no playback mutations and shared export composition.');
