// Source and optional generated-bundle checks; no browser or recording devices.
import assert from 'node:assert/strict';
import {readFileSync, readdirSync, existsSync} from 'node:fs';
import {basename, dirname, join} from 'node:path';
import {readRecorderCssSources} from './read-recorder-css-sources.mjs';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const files = readdirSync(new URL('../assets/recorder/', import.meta.url)).sort();
const runtime = read('src/app/utils/runtime.rs');
assert.deepEqual([...runtime.matchAll(/"\/assets\/recorder\/([^"]+\.css)"/g)].map(([, name]) => name), files,
  'Every recorder module must be registered in static-head path order');
files.forEach((name, index) => {
  assert(name.startsWith(String(index).padStart(2, '0') + '-'), 'Preserve numeric cascade order');
  const css = read('assets/recorder/' + name);
  assert(css.trimEnd().split(/\r?\n/).length < 500, name + ' must remain below the production limit');
  assert.doesNotMatch(css, /@import\b|data-theme="light"|color-scheme:\s*light/);
});
assert.match(readRecorderCssSources(), /\.workspace-stage\.is-preparing-editor/);
assert.match(readRecorderCssSources(), /@media \(prefers-reduced-motion: reduce\)/);

if (process.argv[2]) {
  const indexPath = process.argv[2];
  const urls = [...readFileSync(indexPath, 'utf8').matchAll(/<link\b[^>]*rel="stylesheet"[^>]*href="([^"]+)"[^>]*>/g)]
    .map(([, href]) => new URL(href, 'https://bundle.invalid/').pathname);
  const names = urls.map(path => basename(path).replace(/-dxh[^.]+(?=\.css$)/, ''));
  // Anchor to the unique entry point; editor styles also contain 00-shell.css.
  const offset = names.indexOf('recorder.css') - files.length;
  assert(offset >= 0, 'Recorder styles must be present before first paint');
  assert.deepEqual(names.slice(offset - 1, offset + files.length + 2),
    ['project_picker.css', ...files, 'recorder.css', 'styles.css'],
    'Preserve internal and neighboring static-head cascade order');
  for (const path of urls.slice(offset, offset + files.length)) {
    assert(existsSync(join(dirname(indexPath), path.replace(/^\/+/, ''))),
      'Every packaged stylesheet link must resolve inside the bundle');
  }
}
console.log('PASS: recorder startup registration, complete bounded modules and cascade order.'
  + (process.argv[2] ? ' Generated HTML and asset links verified.' : ''));
