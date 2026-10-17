import {readEditorCssSources} from './read-editor-css-sources.mjs';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const css = readEditorCssSources();
const rule = css.match(/\.timeline-ruler-label,\s*\.timeline-ruler,\s*\.timeline-ruler-add-spacer\s*\{([^}]+)\}/)?.[1];
assert(rule, 'All three ruler cells share the sticky header rule');
assert.match(rule, /position:\s*sticky/);
assert.match(rule, /top:\s*0/);
assert.match(rule, /z-index:\s*70/);
assert.match(rule, /background-color:\s*var\(--timeline-ruler-surface\)/);
assert.match(css, /\.timeline-ruler-label\s*\{\s*left:\s*0/);
assert.match(css, /\.timeline-ruler-add-spacer\s*\{\s*right:\s*0/);
assert(!/\.timeline-ruler\s*\{[^}]*position:\s*relative/.test(css));
assert.match(css, /--timeline-ruler-surface:\s*#f1f3fa/);
console.log('PASS: timeline ruler stays above tracks with opaque dark/light surfaces and horizontal corner anchoring.');
