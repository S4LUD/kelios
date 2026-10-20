// Check the actual served/packaged frontend, not merely Rust/CSS source.
// No browser, native window, camera access or IPC commands.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const input = process.argv[2] ?? 'target/dx/kelios-ui/debug/web/public';
const remote = /^https?:\/\//.test(input);
const base = remote ? new URL(input.endsWith('/') ? input : `${input}/`) : null;
async function read(path, binary = false) {
  if (!remote) return readFileSync(resolve(input, path), binary ? undefined : 'utf8');
  const response = await fetch(new URL(path, base));
  assert(response.ok, `Could not read ${path}: HTTP ${response.status}`);
  return binary ? Buffer.from(await response.arrayBuffer()) : response.text();
}
const html = await read('index.html');
const wasm = await read('wasm/kelios-ui_bg.wasm', true);
for (const marker of ['data-camera-appearance-layout', 'cards-v2', 'camera-background-grid', 'camera-filter-grid', 'camera-mirror-switch', 'recorder-camera-appearance-shell', 'Camera appearance', 'set_camera_zoom', 'camera-zoom-compact', 'Camera content zoom', 'camera-menu-open', 'camera-appearance-dismiss']) {
  assert(wasm.includes(Buffer.from(marker)),
    `STALE FRONTEND: compiled WASM lacks ${marker}. Source checks are not enough; rebuild the served frontend.`);
}
assert(!wasm.includes(Buffer.from('camera-source-disclosure')),'Stale frontend still contains camera source disclosure');
const stylesheet = [...html.matchAll(/href="([^"]*02-floating-controls[^"?]*\.css)(?:[^"]*)"/g)][0]?.[1];
assert(stylesheet, 'Floating control stylesheet must be packaged in the document head');
const cssPath = stylesheet.replace(/^\.?\//, '').replace(/^\.?\//, '');
const css = await read(cssPath);
assert(css.includes('--surface-raised:#24252c'), 'Camera panel must package its own opaque surface color');
for (const selector of ['#camera-appearance-panel', '.camera-background-grid', '.camera-filter-grid', '.camera-mirror-switch', '.camera-looks-grid', '.recorder-camera-appearance-shell']) {
  assert(css.includes(selector), `Camera Appearance stylesheet lacks ${selector}`);
}
const homeStylesheet=[...html.matchAll(/href="([^"]*01-home[^"?]*\.css)(?:[^"]*)"/g)][0]?.[1];
assert(homeStylesheet,'Recorder home stylesheet must be packaged');
const homeCss=await read(homeStylesheet.replace(/^\.?\//,'').replace(/^\.?\//,''));
assert(homeCss.includes('body:has(.recorder-mode-bar.camera-menu-open) .workspace-switcher'),
  'Packaged recorder CSS must suppress overlapping workspace navigation');
assert(homeCss.includes('height:calc(100% - 58px)'), 'Camera backdrop must leave the native titlebar accessible');
assert(/\.app-titlebar:{1,2}after\s*\{[^}]*pointer-events:none/.test(homeCss),
  'Header scrim must be included without intercepting native-style controls');
const swatchRule=css.match(/\.camera-bg-scene\.scene-color:{1,2}before\s*\{([^}]*)\}/)?.[1]??'';
assert(swatchRule.includes('width:22px') && swatchRule.includes('height:22px'),
  'Camera color must use a compact thumbnail swatch');
console.log('PASS: actual frontend WASM and stylesheet contain the matching camera layout, cards, switch and legacy-update fallback.');
