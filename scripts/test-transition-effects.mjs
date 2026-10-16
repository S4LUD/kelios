import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/transition-effects.js',import.meta.url),'utf8');
const calls=[],deleted=[];let id=0;
const gl=new Proxy({COMPILE_STATUS:1,LINK_STATUS:2,TEXTURE0:10,
  createShader:()=>++id,createProgram:()=>++id,createTexture:()=>++id,
  getShaderParameter:()=>true,getProgramParameter:()=>true,isContextLost:()=>false,
  getExtension:()=>null,
  getUniformLocation:(_,name)=>name,uniform1i:(...args)=>calls.push(args),uniform1f:(...args)=>calls.push(args),
  deleteTexture:value=>deleted.push(['texture',value]),deleteProgram:value=>deleted.push(['program',value]),deleteShader:value=>deleted.push(['shader',value]),
},{get:(object,key)=>key in object?object[key]:(...args)=>calls.push([key,...args])});
const surface={width:0,height:0,getContext:name=>{assert.equal(name,'webgl2');return gl;}};
const create=new Function('document',`${source};return createTransitionRenderer;`)({createElement:()=>surface});
const renderer=create();assert.equal(renderer.keys.length,18);assert.equal(new Set(renderer.keys).size,18);
for(const [index,key]of renderer.keys.entries()){
  assert.equal(renderer.render({}, {},key,.35,192,116),surface);
  assert(calls.some(call=>call[0]==='kind'&&call[1]===index));
}
assert.throws(()=>renderer.render({}, {},'unknown',.5,192,116),/Unknown/);
renderer.dispose();renderer.dispose();assert.equal(deleted.filter(call=>call[0]==='texture').length,2);assert.equal(deleted.filter(call=>call[0]==='shader').length,2);assert.equal(deleted.filter(call=>call[0]==='program').length,1);
assert.throws(()=>renderer.render({}, {},'fade',.5,192,116),/unavailable/);
assert.throws(()=>new Function('document',`${source};return createTransitionRenderer();`)({createElement:()=>({getContext:()=>null})}),/WebGL 2/);
const catalog=readFileSync(new URL('../crates/kelios-project/src/lib.rs',import.meta.url),'utf8');
for(const key of renderer.keys)assert(catalog.includes(`=>"${key}"`));
console.log('PASS: all 18 compositor keys, bounded shared GPU resources, explicit failure, and idempotent cleanup. Mocked GL does not establish shader pixels.');

// Exercise the actual gallery script, including category refresh and teardown.
const gallerySource=readFileSync(new URL('../assets/transition-gallery.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
const listeners=new Map(),documentListeners=new Map(),frames=new Map();let receive,contexts=0,released=0,observed=false,reduced=false,observer;
const ctx=new Proxy({createLinearGradient:()=>({addColorStop(){}})},{get:(object,key)=>object[key]||(()=>{})});
const cards=['none',...renderer.keys].map(key=>{const canvas={width:192,height:116,isConnected:true,dataset:{transitionKind:key},getContext:()=>ctx};const card={querySelector:()=>canvas};canvas.closest=()=>card;return canvas;});
const gallery={querySelectorAll:()=>cards,closest:()=>null,contains:()=>false,addEventListener:(name,callback)=>listeners.set(name,callback),removeEventListener:name=>listeners.delete(name)};
const document={hidden:false,querySelector:()=>gallery,createElement:()=>({getContext:()=>ctx}),addEventListener:(name,callback)=>documentListeners.set(name,callback),removeEventListener:name=>documentListeners.delete(name)};
const task=new AsyncFunction('document','createTransitionRenderer','requestAnimationFrame','cancelAnimationFrame','MutationObserver','matchMedia','performance','dioxus',gallerySource)(
  document,()=>{contexts++;return {render:()=>({}),dispose:()=>released++};},callback=>{frames.set(1,callback);return 1;},id=>frames.delete(id),
  class{constructor(callback){observer=callback;}observe(){observed=true;}disconnect(){observed=false;}},()=>({matches:reduced}),{now:()=>0},{recv:()=>new Promise(resolve=>receive=resolve)});
assert.equal(contexts,1,'All 18 samples must share a context');assert(observed);assert.equal(frames.size,0,'Idle cards must not run animation loops');
listeners.get('pointerover')({target:cards[1]});assert.equal(frames.size,1);frames.get(1)(750);
documentListeners.get('visibilitychange')();assert.equal(frames.size,0,'Hidden documents stop samples');
reduced=true;listeners.get('focusin')({target:cards[2]});assert.equal(frames.size,0,'Reduced motion disables animated samples');
observer();assert.equal(contexts,1,'Filtering categories must reuse the renderer');
receive({stop:true});await task;assert.equal(released,1);assert.equal(listeners.size,0);assert.equal(documentListeners.size,0);assert(!observed);assert.equal(frames.size,0);
console.log('PASS: gallery uses one context, idles without RAF, respects reduced motion, pauses on visibility changes, and releases listeners/observers.');
