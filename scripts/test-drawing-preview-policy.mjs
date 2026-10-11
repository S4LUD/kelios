import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const config=JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json',import.meta.url),'utf8'));
for(const name of ['csp','devCsp']){
  const directive=config.app.security[name].split(';').map(value=>value.trim()).find(value=>value.startsWith('connect-src '));
  const sources=directive.split(/\s+/).slice(1);
  assert(sources.includes('asset:')&&sources.includes('http://asset.localhost'),`${name} must allow local drawing JSON fetches`);
  assert(!sources.includes('*')&&!sources.includes('http:')&&!sources.includes('https:'),'do not open arbitrary network access');
}
const view=readFileSync(new URL('../src/app/features/editor/editor_annotations.rs',import.meta.url),'utf8');
assert(view.includes('error.set('),'drawing load failures must not silently disappear');
console.log('Drawing preview policy guards passed: release/dev local-asset fetch allowed, network scope unchanged, load failures surfaced.');
