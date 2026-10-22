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

// Camera Appearance must not inherit dropdown spacing, the 320px dropdown cap,
// or the application-wide flex:1 button rule on its close button.
const camera = read('src/app/features/recorder/camera_controls.rs');
const cameraViews = read('src/app/features/recorder/camera_appearance_views.rs');
const cameraCss = read('assets/overlays/02-floating-controls.css');
assert.match(cameraCss, /\.camera-avatar-spinner\s*\{[^}]*display:inline-block;[^}]*box-sizing:border-box;[^}]*flex:0 0 12px;[^}]*width:12px;[^}]*height:12px;/,
  'Avatar loading spans must retain square dimensions inline and in flex progress rows');
// Layout safeguards only: these do not replace checking the painted WebView.
assert.match(cameraCss, /#camera-appearance-panel\s*\{[^}]*padding:16px 0;/,
  'Keep horizontal spacing inside the scroller so its scrollbar reaches the panel edge');
assert.match(cameraCss, /\.camera-appearance-content\s*\{[^}]*min-width:0;[^}]*padding:2px 8px 2px 16px;[^}]*overflow-x:hidden;[^}]*overflow-y:auto;[^}]*scrollbar-gutter:stable;/,
  'The content owns its padding and must not gain a horizontal scrollbar');
assert.match(cameraCss, /#camera-appearance-panel > :is\([^}]+\)\s*\{margin-inline:16px;min-width:0;/,
  'Fixed header and footer spacing must stay independent of scroll geometry');
assert.match(cameraCss, /\.camera-avatar-controls \.picker-wrap\.custom-picker\s*\{width:100%;max-width:100%;min-width:0;/,
  'Avatar dropdowns must shrink within the scrollable column');
assert.match(cameraCss, /button:not\(\.camera-mirror-switch\)[^{]+:not\(\.avatar-recenter\):not\(\.avatar-position-toggle\)\s*\{/,
  'Full-width action styles must not override compact tracking and position controls');
assert.match(cameraCss, /\.camera-enhance-control\s*\{[^}]*min-width:0;[^}]*grid-template-columns:minmax\(0,1fr\);/);
assert.match(cameraCss, /\.camera-avatar-body\s*\{[^}]*grid-template-columns:minmax\(0,1fr\);/);
const cameraRoot = camera.match(/id:\s*"camera-appearance-panel"\s*,\s*class:\s*"([^"]+)"/);
assert(cameraRoot, 'Camera Appearance needs its dedicated layout root');
assert(!cameraRoot[1].split(/\s+/).includes('dropdown-menu'),
  'Shared dropdown rules must not override Camera Appearance');
assert.match(cameraCss, /#camera-appearance-panel\s*\{[^}]*max-height:var\(--camera-popup-max-height,560px\)/);
assert.match(cameraCss, /#camera-appearance-panel\s*\{[^}]*background:var\(--surface-raised\)/,
  'An opaque surface keeps desktop text from showing through the panel');
assert.match(cameraCss, /\.camera-appearance-menu \.camera-panel-close\s*\{[^}]*flex:0 0 30px/,
  'The close button must not stretch');
assert.match(cameraViews, /class:"camera-background-grid"/);
assert.match(cameraViews, /role:"switch",aria_labelledby:"camera-mirror-label",aria_checked:/);
assert.doesNotMatch(camera, /Soft person cutout\.|Applied to camera recording, not screen video\./,
  'Do not restore the repeated panel footnotes');
const modes = read('src/app/features/recorder/recorder_modes.rs');
const overlays = read('src/app/screens/overlays.rs');
assert.doesNotMatch(camera,/camera-source-disclosure|list_cameras|change_camera_source/,
  'Appearance panel must not fetch or render camera source controls');
assert.doesNotMatch(modes,/recorder-camera-source|title: "Camera source"/,
  'Recorder appearance panel must not inject a camera source section');
assert.match(modes, /super::camera_controls::CameraAppearancePanel\s*\{/,
  'Recorder camera control must expose the shared appearance panel');
assert.match(modes, /keep_mounted:\s*true/,
  'Closing recorder appearance must not cancel pending picture saves');
assert.match(camera, /if !embedded \{ super::overlays::set_transparent_document_background\(\); \}/,
  'Embedded camera appearance must not make the recorder document transparent');
assert.doesNotMatch(overlays, /set_camera_controls_menu|bubble-control-icon[^\n]*Palette/,
  'Camera preview toolbar must not retain the moved appearance button');
assert.match(cameraCss, /\.recorder-camera-appearance-shell\s*\{[^}]*--camera-popup-max-height:calc\(100vh - 96px\)/,
  'Embedded camera appearance must fit the recorder viewport');
assert.match(cameraCss, /#camera-appearance-panel\s*\{[^}]*--surface-raised:#[0-9a-f]{6};/i,
  'Camera surface must define an opaque local color, not inherit recorder translucency');
const homeCss=read('assets/recorder/01-home.css');
assert.match(homeCss,/body:has\(\.recorder-mode-bar\.camera-menu-open\) \.workspace-switcher\s*\{[^}]*visibility:hidden;[^}]*pointer-events:none/,
  'Hide workspace navigation outside the recorder stacking context while camera settings are open');
assert.match(modes, /recorder-mode-bar menu-open camera-menu-open/);
assert.match(modes, /recorder-source-mode menu-expanded/,
  'The expanded source must layer above later sibling controls');
assert.match(homeCss, /button\.recorder-source-menu-dismiss\.camera-appearance-dismiss:hover\s*\{[^}]*background:rgba\(5,7,12,\.56\)/,
  'Outside-click dismissal must dim the busy recorder behind the panel');
assert.match(homeCss,/body:has\(\.recorder-mode-bar\.camera-menu-open\) \.app-titlebar::after\s*\{[^}]*inset:0;[^}]*background:rgba\(5,7,12,\.56\);[^}]*pointer-events:none/,
  'The header needs the same scrim without disabling window controls or drag');
assert.match(cameraCss,/\.camera-bg-scene\.scene-color::before\s*\{[^}]*width:22px;[^}]*height:22px;[^}]*background:var\(--camera-sample-color/,
  'Selected camera color should be represented by a small swatch');
assert.doesNotMatch(cameraCss,/\.camera-bg-scene\.scene-color\s*\{[^}]*background:var\(--camera-sample-color/,
  'Do not fill the entire thumbnail with the selected color');
const config = JSON.parse(read('src-tauri/tauri.conf.json'));
assert.equal(config.app.windows.find(window => window.label === 'camera-controls-menu').width, 352);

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
