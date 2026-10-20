// Source-wiring regressions, not a substitute for a compiled/UI playback test.
// No app build, browser automation, server, or native recording is started.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const ui = source('src/app/features/editor/caption_timeline.rs');
const commit = source('src/app/features/editor/captions/drag_commit.rs');
const drop = ui.split('onpointerup:move |event| {')[1].split('onpointercancel:')[0];

assert(drop.indexOf('drag_commit::submit(') < drop.indexOf('release_pointer_capture('),
  'Pending save must be installed before releasing pointer capture');
assert.match(drop, /if save\s*\{\s*drag_commit::submit\(/);
assert.match(drop, /else\s*\{\s*dragging.set\(None\)/,
  'Only rejected, unchanged or inactive drops clear their preview on release');
assert.match(drop, /drag\.active && drag\.valid && drag\.matches_project/);
assert.match(drop, /\(drag\.start,drag\.end\)!=\(drag\.next_start,drag\.next_end\)/);
assert.match(drop, /if drag\.committing/);
for (const event of ['onpointercancel:', 'onlostpointercapture:']) {
  const handler = ui.split(event)[1].split('\n')[0];
  assert.match(handler, /!d\.committing/);
  assert.match(handler, /d\.pointer==event\.data\(\)\.pointer_id\(\)/);
}
assert.match(ui, /drag\.committing \|\| drag\.id!=pointer_id/,
  'Pointer movement after a drop cannot change the submitted position');
assert.match(ui, /d\.id==segment\.id && d\.active/,
  'Pending positions must remain visible, not only actively held pointers');
assert.match(ui, /use_drop\(move \|\| \{\s*if \*saving\.peek\(\)/,
  'Unmount during a save must release this component’s busy state');
assert.match(commit, /drag\.committing = true;[\s\S]*dragging\.set\(Some\(drag\.clone\(\)\)\);[\s\S]*spawn\(async/);
assert.match(commit, /wait_for_editor_edits\(\)\.await/);
assert.match(commit, /invoke\("get_editor_session"/);
assert.match(commit, /"expectedOutputPath"/);
assert.match(commit, /"expectedSessionId"/);
assert.match(commit, /"expectedRevision": current\.edit_revision/);
assert.match(commit, /current\.project != \*drag\.project/);
assert.match(commit, /if drag\.matches_project\(session\.peek\(\)\.as_ref\(\)\) \{\s*match result/,
  'A late reply must not overwrite a changed or reopened project');
assert(commit.indexOf('current.project = result.project') < commit.lastIndexOf('dragging.set(None)'),
  'Apply confirmed timing before removing the pending preview');
assert.match(commit, /Err\(message\) => error\.set\(message\)/);
assert.match(commit, /can_undo\.set\(result\.can_undo\)/);
assert.match(commit, /can_redo\.set\(result\.can_redo\)/);
assert.match(commit, /EditOperation::SetCaptionTiming/);
assert.doesNotMatch(commit, /TransformSelection|SetTrackSpeed|Split\s*\{|DeleteClip|SetTransition/,
  'The fix must not change other clips or replace caption movement rules');
console.log('PASS: caption drop preview survives pointer release until save resolution; failures and stale sessions are guarded.');
