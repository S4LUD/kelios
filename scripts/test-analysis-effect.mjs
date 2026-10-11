// Offline source-level guard; not a substitute for Windows project-open QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../src/app/features/editor/editor_ai_analysis.rs',import.meta.url),'utf8');
const begin=source.indexOf('let current = session');
const end=source.indexOf('let choose =',begin);
assert(begin>=0&&end>begin);
const effect=source.slice(begin,end);
assert(!/analysis_epoch\s*\(\s*\)/.test(effect),'owner reset must not subscribe to its own epoch');
assert(/analysis_epoch\.peek\(\)/.test(effect),'epoch increment must be an untracked read');
assert(/owner_active\.peek\(\)\s*!=\s*Some\(is_active\)/.test(effect),'reset on activity transitions, not every inactive render');
assert(!/\|\|\s*!active\(\)/.test(effect),'inactive state must not unconditionally trigger reset');
console.log('Analysis effect guards passed: untracked epoch, activity transitions, no collapsed-state reset loop.');
