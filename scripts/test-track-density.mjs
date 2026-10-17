import {readEditorCssSources} from './read-editor-css-sources.mjs';
import {readEditorPanelSources, readEditorTimelineSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const script=read('assets/editor-window-layout.js');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
for (const initial of [undefined,'true','false']) {
  let value=initial, emit, shutdown, disconnected=0;
  const sent=[];
  const root={getAttribute:name=>{assert.equal(name,'data-window-maximized');return value;}};
  class Observer {
    constructor(callback){emit=callback;}
    observe(target,options){assert.equal(target,root);assert.deepEqual(options.attributeFilter,['data-window-maximized']);}
    disconnect(){disconnected++;}
  }
  const running=new AsyncFunction('document','MutationObserver','dioxus',script)(
    {documentElement:root},Observer,{send:message=>sent.push(message),recv:()=>new Promise(resolve=>{shutdown=resolve;})});
  assert.deepEqual(sent,[initial==='true']);
  emit();assert.equal(sent.length,1,'Repeated native resize notifications must not rerender the timeline');
  value=initial==='true'?'false':'true';emit();
  assert.deepEqual(sent,[initial==='true',initial!=='true']);
  emit();assert.equal(sent.length,2);
  value=initial;emit();assert.equal(sent.length,3,'Restoring window state must restore its density preference');
  shutdown(true);await running;assert.equal(disconnected,1,'Unmount must remove the native-state observer');
}
const timeline=readEditorTimelineSources();
assert.match(timeline,/aria_label:"Compact tracks",aria_pressed:compact/);
assert.match(timeline,/span \{"Compact tracks"\}/,'Density toggle must explain itself without an icon tooltip');
assert.doesNotMatch(timeline,/lucide_dioxus::Rows3/);
assert.match(timeline,/density_preference.with_mut\(\|preference\|preference.toggle\(window_maximized\(\)\)\)/);
assert.match(timeline,/if compact \{" compact"\}else\{""\}/);
assert.match(timeline,/use_drop\(move \|\| \{\s*if let Some\(watcher\)/);
const css=readEditorCssSources();
assert.match(css,/button.timeline-tool-button:disabled:hover \{ opacity:1; color:#777b89;/,
  'Disabled toolbar icons must remain visible instead of inheriting whole-button fading');
assert.match(css,/button.timeline-tool-button > svg \{ display:block; flex:none; overflow:visible;/);
assert.match(timeline,/class: "timeline-tool-button timeline-delete-button",[\s\S]*?disabled: busy\(\) \|\| !can_delete_selected,[\s\S]*?Trash \{ size: 17, stroke_width: 2 \}/,
  'Keep the trash artwork mounted and retain selection/busy deletion guards');
assert.match(css,/\.editor-window \.editor-timeline\.compact:not\(\.expanded\):not\(\.minimized\) \{ height:208px;/);
assert.match(css,/\.editor-timeline\.compact \.timeline-track-row \{ height:36px;/);
assert.match(css,/\.editor-rail-tools \{[^}]*min-height:0;[^}]*overflow-y:auto;/);
assert.match(css,/\.editor-tool-rail \{ --editor-rail-item-height:58px;[^}]*overflow-y:hidden;/);
assert.match(readEditorPanelSources(),/div \{class:"editor-rail-tools",\s*for \(value,label\) in EDITOR_TOOL_TABS/);
console.log('PASS: native maximize/restore observation, duplicate suppression, teardown, manual density toggle, compact rows and independently scrolling tool rail. Desktop geometry remains unverified.');
