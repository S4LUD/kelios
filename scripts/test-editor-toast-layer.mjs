// Source-contract checks only; no desktop build or visual automation.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const css = source('assets/editor/01-effects.css');
const rule = css.match(/\.editor-window > \.toast\.app-toast\s*\{([^}]+)\}/)?.[1];
assert(rule, 'Success and error toasts share an editor-only root layer');
assert.match(rule, /top:\s*64px/);
assert.match(rule, /right:\s*16px/);
assert.match(rule, /bottom:\s*auto/);
assert.match(rule, /max-height:\s*calc\(100vh - 80px\)/);
assert.match(rule, /overflow:\s*auto/);
const layer = Number(rule.match(/z-index:\s*(\d+)/)?.[1]);
const timeline = source('assets/editor/07-timeline.css');
for (const match of timeline.matchAll(/z-index:\s*(\d+)/g)) {
  assert(layer > Number(match[1]), 'Toast must clear timeline cards, playhead and menus');
}
const exportLayer = Number(source('assets/editor/02-navigation.css')
  .match(/\.editor-export-modal-layer\s*\{[^}]*z-index:\s*(\d+)/)?.[1]);
assert(layer < exportLayer, 'Blocking export dialogs must retain modal precedence');
const ui = source('src/app/screens/editor_window.rs');
assert.match(ui, /\}\s*\/\/ Keep notifications outside workspace\/timeline stacking contexts\.\s*narration_creator::VoicePackInstallationNotice \{\}\s*if !error\.read\(\)\.is_empty\(\)/);
assert.match(ui, /AppToast \{title:voiceover_notice_title/);
assert(ui.includes('sleep_ms(5000).await'));
assert(ui.includes('sleep_ms(160).await'));
assert(ui.includes('voiceover_notice_expires(&message,&current_error)'));
assert(ui.includes('*epoch==token'), 'An older timer must not dismiss a newer notification');
assert(css.includes('[data-toast-closing="true"]'));
assert.match(source('src/app/components/toast.rs'), /"toast app-toast editor-error-toast".*"toast app-toast"/);
assert.match(source('assets/overlays/04-notifications.css'), /\.toast\s*\{[^}]*bottom:\s*16px/,
  'Recorder notification positioning is unchanged');
console.log('PASS: editor notifications share a top-right layer above timeline selections and menus.');
