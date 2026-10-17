// Startup/cascade wiring only; this does not launch a browser or the app.
import assert from 'node:assert/strict';
import {readFileSync, readdirSync, existsSync} from 'node:fs';
import {basename, dirname, join} from 'node:path';
import {readEditorCssSources} from './read-editor-css-sources.mjs';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const files = readdirSync(new URL('../assets/editor/', import.meta.url)).sort();
const runtime = read('src/app/utils/runtime.rs');
const declared = [...runtime.matchAll(/"\/assets\/editor\/([^"]+\.css)"/g)]
  .map(([, name]) => name);
assert.deepEqual(declared, files, 'Every CSS module must be registered in static-head path order');
files.forEach((name, index) => {
  assert(name.startsWith(String(index).padStart(2, '0') + '-'), 'Preserve numeric cascade order');
  assert(read('assets/editor/' + name).trimEnd().split(/\r?\n/).length < 500,
    name + ' must remain below the production size limit');
});
assert.doesNotMatch(readEditorCssSources(), /@import\b/, 'Do not add delayed import loading chains');
assert.match(readEditorCssSources(), /--editor-surface: #1e2029;/);

// Optional generated index validates the packager, not merely Rust source order.
if (process.argv[2]) {
  const indexPath = process.argv[2];
  const html = readFileSync(indexPath, 'utf8');
  const links = [...html.matchAll(/<link\b[^>]*rel="stylesheet"[^>]*href="([^"]+)"[^>]*>/g)]
    .map(([, href]) => new URL(href, 'https://bundle.invalid/').pathname);
  const names = links.map(path => basename(path).replace(/-dxh[^.]+(?=\.css$)/, ''));
  const start = names.indexOf(files[0]);
  assert(start >= 0, 'CSS modules must be emitted before the first paint');
  assert.deepEqual(names.slice(start, start + files.length), files,
    'Generated static head must preserve the complete editor cascade');
  for (const path of links.slice(start, start + files.length)) {
    assert(existsSync(join(dirname(indexPath), path.replace(/^\/+/, ''))),
      'Every generated stylesheet link must resolve inside the bundle');
  }
}
console.log('PASS: complete startup CSS registration, bounded modules and preserved cascade order.'
  + (process.argv[2] ? ' Generated HTML and packaged asset links verified.' : ''));
