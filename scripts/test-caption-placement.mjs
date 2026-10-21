// UI/source contract checks. Rust behavioral cases are colocated with the helper;
// this offline check does not compile or launch the desktop application.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const ui = read('src/app/features/editor/editor_tools/captions_panel.rs');
const placement = read('src/app/features/editor/editor_tools/caption_placement.rs');
const timeline = read('src/app/features/editor/caption_timeline.rs');
assert.match(timeline, /caption_duration_label\(time_map\.span\(preview\.0,preview\.1\.saturating_sub\(preview\.0\)\)\.1,ticks\)/,
  'Duration badge must follow live trim and multi-selection preview timing');
assert.match(timeline, /class:"timeline-caption-duration",aria_hidden:"true","\{duration_label\}"/);
assert.match(timeline, /Duration \{\}/, 'Duration must also be available in the caption accessible name');
const badge = read('assets/editor/07-timeline.css').match(/\.timeline-caption-duration\s*\{([^}]+)\}/)?.[1];
for (const property of ['position:absolute','top:3px','left:10px','background:','pointer-events:none']) {
  assert(badge.includes(property), 'Badge stays inside the clip without moving it or stealing drag/trim input');
}
const textField = ui.match(/textarea\s*\{([\s\S]*?)\n\s*\}/)?.[1];
assert(textField, 'Caption text must use a multiline textarea');
assert.match(textField, /rows: "5"/);
assert.match(textField, /value: "\{caption_text\}"/);
assert.match(textField, /disabled: controls_saving/);
assert.match(textField, /oninput: move \|event\| caption_text\.set\(event\.value\(\)\)/);
const textStyle = read('assets/editor/06-preview.css').match(/textarea\.editor-caption-text\s*\{([^}]+)\}/)?.[1];
assert.match(textStyle, /resize:vertical/);
assert.match(textStyle, /box-sizing:border-box/);
assert.match(textStyle, /max-height:320px/);
assert.match(textStyle, /overflow-y:auto/);
assert.match(ui, /let mut custom_timing = use_signal\(\|\| false\)/);
assert.match(ui, /use_effect\(move \|\| \{\s*if custom_timing\(\) \{ return; \}/,
  'Automatic defaults must never overwrite manually entered timing');
assert.match(ui, /let placement = if custom_timing\(\)/);
assert.match(ui, /caption_placement::next_slot\(&active\.project\)/,
  'Add must calculate against the current project instead of reusing 0–3s');
assert.match(ui, /if busy\(\) \|\| import_busy\(\) \|\| editor_commands::editor_edits_pending\(\)/,
  'Repeated clicks must not queue overlapping additions before the first save');
assert.match(ui, /No room for another caption/);
assert.match(ui, /This overlaps another caption/);
assert.match(ui, /EditOperation::AddCaption \{\s*start_ticks,\s*end_ticks,\s*text,/);
assert.match(placement, /project\.transcripts\.first\(\)/,
  'Placement must use the same destination lane as native AddCaption');
assert.match(placement, /occupied\.sort_unstable\(\)/);
assert.match(placement, /if next_end <= start/);
assert.match(placement, /start = start\.max\(next_end\)/);
assert.match(placement, /next_start\.min\(project\.duration_ticks\)\.saturating_sub\(start\)/);
assert.match(placement, /start \+ desired\.min\(gap\)/,
  'A short gap must not make a new default caption overlap its neighbor');
assert.match(placement, /desired\.min\(remaining\)/);
assert.match(placement, /fn next_slot\(project: &ProjectManifest\)/,
  'Finding a slot must not mutate existing captions, media, or duration');
assert.match(placement, /repeated_default_captions_are_adjacent_and_keep_duplicate_text/);
assert.match(placement, /existing_captions_are_not_moved_and_gaps_are_respected/);
assert.match(placement, /short_and_empty_videos_have_bounded_default_placement/);
console.log('PASS: default captions find free adjacent timing; custom timing, queued saves, bounded gaps and no-room errors are guarded.');
