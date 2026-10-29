import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const help=read('src/app/components/info_hint.rs');
assert.match(help,/button \{[^\n]*aria_label:"About \{label\}"/);
assert.match(help,/role:"tooltip","popover":"auto"/,'Help floats in the top layer instead of expanding layout');
assert.match(help,/use_drop/,'Unmounting removes tooltip listeners');
assert.doesNotMatch(help,/details \{|summary \{/);
assert.match(help,/onpointerdown:move \|event\|event.stop_propagation\(\)/,'Help must not start an underlying editor gesture');
assert.doesNotMatch(help,/dangerous_inner_html/,'Help content stays escaped');
const css=read('assets/styles.css');
assert.match(css,/:focus, :focus-visible \{outline:none !important;outline-offset:0 !important;box-shadow:none !important;/,'No keyboard focus outlines or glow on any element');
assert.match(css,/context-help-tooltip \{position:fixed/);
assert.match(css,/button.context-help-toggle \{[^}]*border:0 !important;[^}]*background:transparent !important;[^}]*box-shadow:none !important;/,'Info icon must stay unboxed');
assert.match(read('assets/overlays/02-floating-controls.css'),/button:not\(.camera-mirror-switch\):not\(.context-help-toggle\)/,'Avatar action-button styling must not box the info icon');
// Real positioning/lifecycle code against a minimal DOM fixture. Native browser
// top-layer paint/light-dismiss itself remains a separate desktop check.
function events(){const handlers=new Map();return {handlers,addEventListener(k,f){handlers.set(k,f);},removeEventListener(k,f){if(handlers.get(k)===f)handlers.delete(k);}};}
const doc=events(),win=events(),attrs=new Map();let open=false,focused=0;
let rect={left:970,right:996,top:640,bottom:666};
const trigger={isConnected:true,getClientRects:()=>[rect],getBoundingClientRect:()=>rect,setAttribute:(k,v)=>attrs.set(k,v),removeAttribute:k=>attrs.delete(k),focus:()=>focused++};
const tooltip={...events(),style:{},getBoundingClientRect:()=>({width:280,height:120}),showPopover:()=>{open=true;},hidePopover:()=>{open=false;},matches:()=>open};
doc.documentElement={clientWidth:1000,clientHeight:700};doc.getElementById=id=>id==='sample'?tooltip:trigger;
const show=vm.runInNewContext('('+read('assets/context-help.js')+')',{document:doc,window:win,requestAnimationFrame:f=>{f();return 1;},cancelAnimationFrame:()=>{}});
show('sample');assert(open);assert.equal(tooltip.style.left,'708px');assert.equal(tooltip.style.top,'513px');assert.equal(attrs.get('aria-expanded'),'true');
show('sample');assert(!open);assert.equal(doc.handlers.size,0);assert.equal(win.handlers.size,0);
rect={left:0,right:26,top:10,bottom:36};show('sample');assert.equal(tooltip.style.left,'12px');assert.equal(tooltip.style.top,'43px');
let prevented=false;doc.handlers.get('keydown')({key:'Escape',preventDefault:()=>prevented=true,stopPropagation:()=>{}});assert(prevented);assert(!open);assert.equal(focused,1);assert.equal(doc.handlers.size,0);
show('sample');open=false;tooltip.handlers.get('toggle')();assert.equal(doc.handlers.size,0,'Native outside dismissal cleans up');
show('sample');win.__keliosInfoTooltips.get('sample')();assert.equal(win.handlers.size,0,'Unmount cleanup');
trigger.isConnected=false;show('sample');assert(!open);
const sections=[
 'src/app/features/recorder/camera_avatar.rs',
 'src/app/components/audio_settings.rs',
 'src/app/features/editor/narration_creator.rs',
 'src/app/features/editor/voxcpm_controls.rs',
 'src/app/features/editor/editor_export.rs',
 'src/app/features/editor/automatic_captions.rs',
 'src/app/features/editor/editor_tools/asset_library.rs',
 'src/app/features/editor/editor_tools/elements_panel.rs',
 'src/app/features/editor/canvas_framing.rs',
 'src/app/features/editor/canvas_background.rs',
 'src/app/features/editor/creator_tools.rs',
 'src/app/screens/settings_screen.rs',
 'src/app/screens/teleprompter.rs',
];
for(const file of sections) assert.match(read(file),/Info(?:Heading|Hint) \{/ ,file+' must use explicit optional help');
assert.match(help,/fn InfoHeading\(label:String,text:String\)/);
assert.match(help,/div \{class:"context-help-heading",[\s\S]*?context-help-label[\s\S]*?InfoHint \{label,text\}/);
assert.match(css,/context-help-heading[^}]*flex-wrap:nowrap/,'Keep labels and icons on the same row');
const vox=read('src/app/features/editor/voxcpm_controls.rs');
for (const label of ['Voice reference audio', 'VoxCPM2']) {
 assert.match(vox,new RegExp('div \\{class:"voiceover-note voiceover-note-with-help",\\s*span \\{[^}]+\\}\\s*InfoHint \\{label:"'+label+'"'),
  label+' help must share a row with its text');
}
assert.match(read('assets/editor/09-creator.css'),/\.voiceover-note-with-help\s*\{[^}]*display:flex;[^}]*align-items:center;/);
for(const required of ['description_count','DESCRIPTION_MAX_CHARS','aria_invalid:description_error.is_some()','I own this voice or have permission','CPU only · Slow generation · High memory use','Reference: 1–30 seconds'])assert(vox.includes(required),'Keep visible: '+required);
assert.match(read('src/app/features/editor/automatic_captions.rs'),/p \{class:"voiceover-note","Applying replaces existing captions\."\}/);
assert.doesNotMatch(read('src/app/features/editor/editor_export.rs'),/Free: up to|Kelios watermark|request_pro/);
assert.match(read('src/app/features/editor/editor_tools/elements_panel.rs'),/p \{class:"editor-panel-hint","Blur is not secure redaction\."\}/);
assert.match(read('src/app/screens/settings_screen.rs'),/note.starts_with\("Required"\)/);
assert(read('src/app/features/recorder/camera_avatar.rs').includes('role:"alert","{error}"'));
console.log('PASS: unboxed floating tooltips, viewport clamp/flip, repeat click, Escape, native-dismiss cleanup, unmount cleanup, global no-focus-ring policy and visible essential warnings. Browser paint remains unverified.');
