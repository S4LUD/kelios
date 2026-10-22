import {readEditorCssSources} from './read-editor-css-sources.mjs';
// Offline control/teardown checks; no browser, media files or GPU needed.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/native-editor-preview.js',import.meta.url),'utf8');
const css=readEditorCssSources();
const nativeCommand=readFileSync(new URL('../src-tauri/src/app/media/gpu_editor_preview.rs',import.meta.url),'utf8');
assert.match(nativeCommand,/const NATIVE_EDITOR_UNDERLAY_VERIFIED: bool = false;/,
  'unverified native underlay must not replace the working browser preview');
assert(nativeCommand.indexOf('if !NATIVE_EDITOR_UNDERLAY_VERIFIED')<nativeCommand.indexOf('.set_background_color('),
  'unverified startup must leave the window/WebView background untouched');
assert.match(css,/html\.native-editor-active \.editor-preview-canvas\s*\{\s*background:transparent !important;/,
  'opaque canvas ancestor must not cover the native video');
assert.match(css,/html\.native-editor-active \.editor-preview-canvas::before\s*\{[^}]*mask-composite:exclude;/,
  'canvas padding background must retain a bounded native aperture');
// Source-level guard only: GPU z-order still requires visual acceptance on Windows.
const nativeSource=readFileSync(new URL('../crates/kelios-capture/src/windows/gpu_preview_media.rs',import.meta.url),'utf8');
assert.match(nativeSource,/root\.AddVisual\(\s*&video\.as_ref\(\)\.unwrap\(\)\.container,\s*true,\s*&plate\.container,?\s*\)/,
  'native video must explicitly sit above the opaque background plate');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
let receive,resolveSync;const commands=[],frames=new Map(),classes=new Set(),listeners=new Map();let frameId=0,clock=100,dialog=false,opening=false,status=1,delay=false,startOk=false;
const box={left:10,top:20,right:650,bottom:380,width:640,height:360};
const style={setProperty(){}};
const root={dataset:{theme:'dark'},style,classList:{contains:v=>classes.has(v),add:v=>classes.add(v),remove:v=>classes.delete(v)}};
const video={dataset:{clipId:'clip-screen'},style:{opacity:'0.75'},getBoundingClientRect:()=>box,
  src:'local-video.mp4',addEventListener:(name,cb)=>listeners.set(name,cb),removeEventListener:name=>listeners.delete(name),
  currentTime:0.5,readyState:4,seeking:false,paused:false,ended:false};
const stageClasses=new Set();
let blurRegion=false;
const stage={classList:{contains:name=>stageClasses.has(name)},getBoundingClientRect:()=>box,querySelector:selector=>selector==='.editor-preview-blur-region'?(blurRegion?{}:null):video};
const canvasProperties=new Map();
const canvas={style:{backgroundColor:'#123456',setProperty:(name,value)=>canvasProperties.set(name,value)},
  getBoundingClientRect:()=>({...box,left:0,top:0,width:700,height:400})};
const editor={style};
const document={documentElement:root,hidden:false,getElementById:id=>id==='editor-preview-canvas'?canvas:stage,
  querySelector:selector=>selector==='.editor-window'?editor:(selector.startsWith('dialog')&&dialog)||(selector.startsWith('.workspace-stage.')&&opening)?{}:null};
const window={__TAURI__:{core:{invoke:async(name,args)=>{commands.push([name,args]);if(name==='start_native_editor_preview')return {ok:startOk};if(delay&&name==='sync_native_editor_preview'){delay=false;return await new Promise(resolve=>{resolveSync=resolve;});}return {ok:true,data:name==='sync_native_editor_preview'?status:null};}}}};
const dioxus={recv:()=>new Promise(resolve=>{receive=resolve;})};
const run=new AsyncFunction('window','document','dioxus','CSS','requestAnimationFrame','cancelAnimationFrame',
  'devicePixelRatio','innerWidth','innerHeight','performance','getComputedStyle',source)(
  window,document,dioxus,{supports:()=>true},cb=>{frames.set(++frameId,cb);return frameId;},id=>frames.delete(id),
  1,1280,720,{now:()=>clock},element=>({background:'linear-gradient(#111,#222)',
    clipPath:'inset(0% 0% 0% 0%)',opacity:element===video&&classes.has('native-editor-active')?'0':'0.75'}));
const micro=async()=>{for(let i=0;i<8;i++)await Promise.resolve();};
async function paint(){clock+=20;const [id,cb]=frames.entries().next().value;frames.delete(id);cb();await micro();}
receive({enabled:true,revision:{session_id:'session',revision:'1'}});await micro();await paint();
assert(!classes.has('native-editor-active'),'rejected native startup must keep browser video visible');
assert(!commands.some(([name])=>name==='sync_native_editor_preview'),'rejected startup must not drive native presentation');
clock+=4000;await paint();
assert(!classes.has('native-editor-active'),'browser preview must remain visible after idle heartbeat');
startOk=true;video.src='verified-test-video.mp4';await paint();
assert(classes.has('native-editor-active'));
assert.equal(canvasProperties.get('--native-editor-canvas-background'),'#123456');
assert.equal(canvasProperties.get('--native-editor-content-x'),'10px');
assert.equal(canvasProperties.get('--native-editor-content-y'),'20px');
await paint();const first=commands.find(([name])=>name==='sync_native_editor_preview')[1];
assert.equal(first.opacity,0.75); // CSS-hidden source must never feed opacity 0 back to native.
assert.equal(first.clipId,'clip-screen');assert.equal(first.sourceSeconds,0.5);
status=0;clock+=500;await paint();assert(classes.has('native-editor-active'),'same-source warm status must retain native frame');
video.seeking=true;video.readyState=1;listeners.get('seeking')();await paint();
assert(classes.has('native-editor-active'),'same-source seek/buffering must not clear presentation');
const seeking=commands.filter(([n])=>n==='sync_native_editor_preview').at(-1)[1];
assert.equal(seeking.clipId,'clip-screen');assert.equal(seeking.seekSerial,1);
video.seeking=false;video.readyState=4;
receive({enabled:true,revision:{session_id:'session',revision:'2'}});await micro();await paint();
assert(classes.has('native-editor-active'),'overlay revision change must not flip renderers');
video.src='other-video.mp4';await paint();assert(!classes.has('native-editor-active'),'new media must wait for readiness');
status=1;clock+=500;await paint();assert(classes.has('native-editor-active'));
status=-1;clock+=500;await paint();assert(!classes.has('native-editor-active'),'failure must restore browser');
video.src='recovered.mp4';status=1;await paint();assert(classes.has('native-editor-active'));
delay=true;video.currentTime+=0.02;await paint();
receive({enabled:false,revision:{session_id:'session',revision:'2'}});await micro();
resolveSync({ok:true,data:1});await micro();
assert(!classes.has('native-editor-active'),'late success must not reactivate a disabled native preview');
receive({enabled:true,revision:{session_id:'session',revision:'2'}});await micro();await paint();
assert(classes.has('native-editor-active'));
for(const guard of ['editor-filter-preview-active','editor-filter-preview-requested']){
delay=true;video.currentTime+=0.02;await paint();
stageClasses.add(guard);classes.delete('native-editor-active');
resolveSync({ok:true,data:1});await micro();
assert(!classes.has('native-editor-active'),'Late native responses must not expose raw pixels after a filter takes presentation');
await paint();assert.equal(commands.filter(([n])=>n==='sync_native_editor_preview').at(-1)[1].clipId,null);
stageClasses.clear();clock+=500;await paint();assert(classes.has('native-editor-active'));
}

delay=true;video.currentTime+=0.02;await paint();opening=true;classes.delete('native-editor-active');
resolveSync({ok:true,data:1});await micro();
assert(!classes.has('native-editor-active'),'Late native responses must not paint ahead of the editor opening fade');
await paint();assert.equal(commands.filter(([n])=>n==='sync_native_editor_preview').at(-1)[1].clipId,null);
opening=false;clock+=500;await paint();assert(classes.has('native-editor-active'));

delay=true;video.currentTime+=0.02;await paint();blurRegion=true;
resolveSync({ok:true,data:1});await micro();
assert(!classes.has('native-editor-active'),'Late native acknowledgements cannot reveal raw pixels under a blur region');
await paint();assert.equal(commands.filter(([n])=>n==='sync_native_editor_preview').at(-1)[1].clipId,null);
blurRegion=false;clock+=500;await paint();assert(classes.has('native-editor-active'));

dialog=true;await paint();assert(!classes.has('native-editor-active'));
assert.equal(commands.filter(([n])=>n==='sync_native_editor_preview').at(-1)[1].clipId,null);
dialog=false;receive({enabled:false,revision:{session_id:'session',revision:'1'}});await micro();await paint();
assert(!classes.has('native-editor-active'));
receive({stop:true});await run;assert.equal(frames.size,0);
assert(commands.some(([name])=>name==='stop_native_editor_preview'));
assert.equal(listeners.size,0);
console.log('Native editor bridge: warm-frame retention, seeks, revisions, source/failure fallback, opacity and teardown checks passed.');
