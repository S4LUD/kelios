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
const bubbleCss=read('assets/editor/09-creator.css');
assert.match(bubbleCss,/@keyframes editor-bubble-in[^\n]*opacity:0;scale:\.95;/);
assert.match(bubbleCss,/@keyframes editor-bubble-out[^\n]*opacity:0;scale:\.96;/);
assert.match(bubbleCss,/prefers-reduced-motion:reduce[^}]*animation:none !important;/s,'Reduced motion must override entry and exit selectors');
const presence=read('src/app/components/bubble_presence.rs');
assert(presence.includes('BUBBLE_EXIT_MS:i32=140'),'Retained menu lifetime matches CSS exit duration');
assert(presence.includes('exit_is_current(ticket,*revision.peek(),source.peek().is_some())'),'A stale exit must not remove a reopened menu');
const dialog=read('src/app/components/app_dialog.rs');
assert(dialog.includes('inert:closing().then_some("")'));
assert(dialog.includes('sleep_ms(bubble_presence::BUBBLE_EXIT_MS).await;'));
assert(dialog.includes('if !floating || prefers_reduced_motion()'),'Modal close and reduced-motion close stay immediate');
for(const file of ['src/app/features/editor/element_editor.rs','src/app/features/editor/timeline_tracks/clip_menu.rs']) {
  assert(read(file).includes('inert:closing.then_some("")'),'Exiting context menus must not accept actions');
}
assert(read('src/app/features/editor/editor_timeline_tracks.rs').includes('bubble_presence::use_bubble_presence(clip_speed_menu)'));
assert(read('src/app/features/editor/element_editor.rs').includes('bubble_presence::use_bubble_presence(actions.menu)'));
const contextMenus=[read('src/app/features/editor/element_editor.rs'),read('src/app/features/editor/timeline_tracks/clip_menu.rs')];
for(const menu of contextMenus) {
  assert(!/class:\s*"element-context-dismiss"/.test(menu),'Outside taps must not dismiss element settings');
  assert(menu.includes('class:"editor-context-close"'),'Persistent popups need a visible explicit close button');
}
assert(read('src/app/features/editor/timeline/toolbar.rs').includes('class:"timeline-menu-dismiss"'),'Whole-track speed closes on outside clicks');
assert.match(read('src/app/features/editor/timeline_tracks/clip_menu.rs'),/if menu.show_speed && !closing && !multiple\s*\{\s*button \{class:"clip-speed-menu-dismiss"/,'Only the single-clip speed popup gets an outside-dismiss layer');
const pin=read('src/app/features/editor/element_inspector_target.rs');
assert(pin.includes('actions.settings_open.set(false);') && pin.includes('current_owner!=*owner.peek()'),'Project changes still invalidate inspector ownership');
assert(pin.includes('if open {settings} else {menu.unwrap_or(selection)}'),'A changed selection must not retarget open settings');
assert(!read('src/app/features/editor/selection/gestures.rs').includes('actions.settings_open.set(false)'),'Pressing outside the inspector must not dismiss it before a drag');
assert(!read('src/app/features/editor/caption_timeline.rs').includes('actions.settings_open.set(false)'),'Caption presses must not dismiss a pinned inspector');

// Reading-heavy Creator tools must not inherit 9px sidebar descriptions.
const creatorCss=read('assets/editor/09-creator.css');
const creatorUi=read('src/app/features/editor/creator_tools.rs');
assert(creatorUi.includes('app-dialog-body creator-tools-body'));
assert(creatorUi.includes('creator-cleanup-intro')&&creatorUi.includes('Nothing is removed automatically.'));
assert.match(creatorUi,/button \{class:"app-primary-action",disabled:scanning\(\)\|\|cleanup_track\(\).is_empty\(\)/,
  'Scanning keeps its existing eligibility guard and a clear primary action');
assert.match(creatorCss,/#creator-tools-dialog \.editor-panel-hint \{[^}]*color:var\(--text-soft\);[^}]*font-size:14px;[^}]*line-height:1\.6;/);
assert.match(creatorCss,/#creator-tools-dialog \.creator-tools-body \{[^}]*min-height:0;[^}]*overflow-y:auto;/,
  'Long results and small windows scroll inside the dialog without hiding Close');
assert.match(creatorCss,/#creator-tools-dialog \.picker-wrap \{ width:100%; max-width:none; \}/);
const luminance=hex=>{
  const rgb=hex.match(/../g).map(value=>parseInt(value,16)/255).map(value=>value<=.04045?value/12.92:((value+.055)/1.055)**2.4);
  return rgb[0]*.2126+rgb[1]*.7152+rgb[2]*.0722;
};
const contrast=(a,b)=>{const values=[luminance(a),luminance(b)].sort((a,b)=>b-a);return (values[0]+.05)/(values[1]+.05);};
const theme=read('assets/styles.css');
const text=theme.match(/--text-soft:\s*#([0-9a-f]{6})/i)[1];
const surface=theme.match(/--surface-raised:\s*#([0-9a-f]{6})/i)[1];
assert(contrast(text,surface)>=4.5,'Creator body copy must have readable contrast on the raised surface');
for(const selector of ['#creator-tools-dialog button.app-primary-action {','#creator-tools-dialog button.app-primary-action:hover:not(:disabled) {']){
  const rule=creatorCss.slice(creatorCss.indexOf(selector)).split('}')[0];
  assert(contrast('ffffff',rule.match(/background:#([0-9a-f]{6})/i)[1])>=4.5,'Primary action labels must remain readable in normal/hover states');
}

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
    const bundledPath=join(dirname(indexPath), path.replace(/^\/+/, ''));
    assert(existsSync(bundledPath),
      'Every generated stylesheet link must resolve inside the bundle');
    if(basename(path).startsWith('06-preview-')) {
      const bundledCss=readFileSync(bundledPath,'utf8');
      const blurRules=[...bundledCss.matchAll(/\.editor-preview-overlay-shell\.editor-preview-blur-region\s*\{([^}]*)\}/g)].map(match=>match[1]);
      assert(blurRules.some(rule=>/(?:^|;)\s*backdrop-filter\s*:/.test(rule)),
        'Processed CSS must retain the standard backdrop-filter declaration for WebView2, not only the unsupported -webkit alias');
    }
  }
}
console.log('PASS: complete startup CSS registration, bounded modules and preserved cascade order.'
  + (process.argv[2] ? ' Generated HTML and packaged asset links verified.' : ''));
