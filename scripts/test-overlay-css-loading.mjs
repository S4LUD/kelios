// Startup/cascade wiring only; no browser, native windows or recording devices.
import assert from 'node:assert/strict';
import {readFileSync, readdirSync, existsSync} from 'node:fs';
import {basename, dirname, join} from 'node:path';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const runtime = read('src/app/utils/runtime.rs');
const files = readdirSync(new URL('../assets/overlays/', import.meta.url)).sort();
const assets = new Map([...runtime.matchAll(
  /static (OVERLAYS(?:_[A-Z_]+)?_CSS): Asset = asset!\(\s*"\/([^"]+)",\s*AssetOptions::css\(\)\.with_static_head\(true\)/g,
)].map(([, name, path]) => [name, path]));
assert.deepEqual([...assets.values()], ['assets/overlays.css', ...files.map(name => 'assets/overlays/' + name)],
  'Every overlay stylesheet must be registered for the static head in cascade order');
const links = [...runtime.matchAll(/link \{ rel: "stylesheet", href: (\w+) \}/g)]
  .map(([, name]) => name);
assert.deepEqual(links.filter(name => /^OVERLAYS(?:_[A-Z_]+)?_CSS$/.test(name)), [...assets.keys()],
  'Each overlay stylesheet must appear exactly once in matching runtime order');
const start = links.indexOf('OVERLAYS_CSS');
assert.deepEqual(links.slice(start - 1, start + assets.size + 1),
  ['PROJECT_PICKER_CSS', ...assets.keys(), 'TELEPROMPTER_CSS'],
  'Preserve the overlay group position in the application cascade');
files.forEach((name, index) => {
  assert(name.startsWith(String(index).padStart(2, '0') + '-'), 'Preserve static-head path order');
  const css = read('assets/overlays/' + name);
  assert(css.trimEnd().split(/\r?\n/).length < 500, name + ' must remain below the production limit');
  assert.doesNotMatch(css, /@import\b|data-theme="light"|color-scheme:\s*light/);
});

// Optional generated index verifies the packager's order and asset availability.
if (process.argv[2]) {
  const indexPath = process.argv[2];
  const html = readFileSync(indexPath, 'utf8');
  const urls = [...html.matchAll(/<link\b[^>]*rel="stylesheet"[^>]*href="([^"]+)"[^>]*>/g)]
    .map(([, href]) => new URL(href, 'https://bundle.invalid/').pathname);
  const names = urls.map(path => basename(path).replace(/-dxh[^.]+(?=\.css$)/, ''));
  const offset = names.indexOf(files[0]);
  assert(offset >= 0, 'Overlay styles must be available before first paint');
  assert.deepEqual(names.slice(offset - 1, offset + files.length + 2),
    ['invisible_notes.css', ...files, 'overlays.css', 'project_picker.css'],
    'Preserve both internal and neighboring static-head cascade order');
  for (const path of urls.slice(offset, offset + files.length)) {
    assert(existsSync(join(dirname(indexPath), path.replace(/^\/+/, ''))),
      'Each packaged stylesheet link must resolve inside the bundle');
  }
}
console.log('PASS: overlay startup registration, complete bounded modules and cascade order.'
  + (process.argv[2] ? ' Generated HTML and asset links verified.' : ''));
