// Offline lifecycle guard for the on-demand visual focus that replaced the
// analysis dialog; not a substitute for Windows project-open QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const source=read('src/app/features/editor/ai_visual_context.rs');
const begin=source.indexOf('let current = session.read()');
const end=source.indexOf('use_effect(',begin);
assert(begin>=0&&end>begin);
const effect=source.slice(begin,end);
assert.doesNotMatch(effect,/\b(?:asset|owner)\s*\(/,'focus reset must not subscribe to the signals it writes');
assert.match(effect,/asset\.peek\(\)/,'focus must be read without subscribing');
assert.match(effect,/\*owner\.peek\(\)\s*!=\s*project\s*\|\|\s*stale/,'reset only for changed project ownership or removed assets');
assert.match(effect,/s\.project\.assets\.iter\(\)\.any/,'removed asset IDs invalidate focus');
assert.match(effect,/asset\.set\(None\)/);
assert.match(effect,/owner\.set\(project\)/);
const selection=source.slice(end);
assert.match(selection,/selected\.read\(\)/,'selection changes invalidate library focus');
assert.match(selection,/if asset\.peek\(\)\.is_some\(\)\s*\{\s*asset\.set\(None\)/,'clear selection focus without a self-subscribing reset loop');
assert.match(read('src/app/screens/editor_window.rs'),/ai_visual_context::use_visual_focus\(session,\s*selected_clip\)/,'focus belongs to the editor window, not a transient panel');
console.log('Visual focus guards passed: project/asset ownership, selection invalidation and untracked reset reads.');
