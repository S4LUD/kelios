import {readProjectSchemaSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/transition-effects.js',import.meta.url),'utf8');
assert.doesNotMatch(source,/size\.x\*0\.04/,'Blur must not smear horizontally');
assert.match(source,/context.filter=`blur\(\$\{sigma\}px\)`/,'Blur must use a dense Gaussian rather than a sparse tap grid');
assert.doesNotMatch(source,/blurPixel\(/,'Sparse diffusion must not remain in the renderer');
assert.match(source,/16\*q\*q\*p\*p/,'Blur strength must ease in and out');
assert.match(source,/smoothstep\(0\.0,1\.0,q\)/,'The dissolve must have smooth endpoints');
assert.match(source,/gl\.TEXTURE_MAG_FILTER,gl\.LINEAR/,'Fractional blur offsets must interpolate rather than jump pixels');
const envelope=q=>16*q*q*(1-q)*(1-q),ease=q=>q*q*(3-2*q);
for(const q of [0,.1,.25,.5,.75,.9,1]){
  assert(Math.abs(envelope(q)-envelope(1-q))<1e-12);
  assert(Math.abs(ease(q)+ease(1-q)-1)<1e-12);
}
assert.equal(envelope(0),0);assert.equal(envelope(1),0);assert.equal(envelope(.5),1);
const calls=[],deleted=[];let id=0;
const gl=new Proxy({COMPILE_STATUS:1,LINK_STATUS:2,TEXTURE0:10,
  createShader:()=>++id,createProgram:()=>++id,createTexture:()=>++id,
  getShaderParameter:()=>true,getProgramParameter:()=>true,isContextLost:()=>false,
  getExtension:()=>null,
  getUniformLocation:(_,name)=>name,uniform1i:(...args)=>calls.push(args),uniform1f:(...args)=>calls.push(args),
  deleteTexture:value=>deleted.push(['texture',value]),deleteProgram:value=>deleted.push(['program',value]),deleteShader:value=>deleted.push(['shader',value]),
},{get:(object,key)=>key in object?object[key]:(...args)=>calls.push([key,...args])});
const surface={width:0,height:0,getContext:name=>{assert.equal(name,'webgl2');return gl;}};
let created=0;const blurContext={filter:'none',drawImage(){}};
const create=new Function('document',`${source};return createTransitionRenderer;`)({createElement:()=>created++===0?surface:{width:0,height:0,getContext:name=>{assert.equal(name,'2d');return blurContext;}}});
const renderer=create();assert.equal(renderer.keys.length,16);assert.equal(new Set(renderer.keys).size,16);
assert(!renderer.keys.includes('gauss'),'Gauss must not be offered in the picker');
assert(!renderer.keys.includes('erase'),'Retired Erase must not be offered or rendered');
assert.throws(()=>renderer.render({}, {},'erase',.5,192,116),/Unknown/);
for(const [index,key]of renderer.keys.entries()){
  const rendered=renderer.render({}, {},key,.35,192,116);
  if(key==='blur')assert.notEqual(rendered,surface);
  else {assert.equal(rendered,surface);assert(calls.some(call=>call[0]==='kind'&&call[1]===index));}
}
assert.doesNotThrow(()=>renderer.render({}, {},'gauss',.5,192,116),'Legacy Gauss input must resolve to the improved Blur renderer');
assert.throws(()=>renderer.render({}, {},'unknown',.5,192,116),/Unknown/);
renderer.dispose();renderer.dispose();assert.equal(deleted.filter(call=>call[0]==='texture').length,2);assert.equal(deleted.filter(call=>call[0]==='shader').length,2);assert.equal(deleted.filter(call=>call[0]==='program').length,1);
assert.throws(()=>renderer.render({}, {},'fade',.5,192,116),/unavailable/);
assert.throws(()=>new Function('document',`${source};return createTransitionRenderer();`)({createElement:()=>({getContext:()=>null})}),/WebGL 2/);
const catalog=readProjectSchemaSources();
for(const key of renderer.keys)assert.match(catalog,new RegExp(`=>\\s*"${key}"`));
console.log('PASS: 16 compositor keys, legacy Gauss compatibility, dense Blur routing, bounded GPU resources and cleanup. Mocked GL does not establish shader pixels.');

// Exercise the actual gallery script, including category refresh and teardown.
const gallerySource=readFileSync(new URL('../assets/transition-gallery.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
const listeners=new Map(),documentListeners=new Map(),frames=new Map();let receive,contexts=0,released=0,observed=false,reduced=false,observer,draws=0,observerOptions;
const ctx=new Proxy({createLinearGradient:()=>({addColorStop(){}})},{get:(object,key)=>object[key]||(()=>{})});
const cards=['none',...renderer.keys].map(key=>{const canvas={width:192,height:116,isConnected:true,dataset:{transitionKind:key},getContext:()=>ctx};const card={querySelector:()=>canvas};canvas.closest=()=>card;return canvas;});
const gallery={querySelectorAll:()=>cards,closest:()=>null,contains:()=>false,addEventListener:(name,callback)=>listeners.set(name,callback),removeEventListener:name=>listeners.delete(name)};
const document={hidden:false,querySelector:()=>gallery,createElement:()=>({getContext:()=>ctx}),addEventListener:(name,callback)=>documentListeners.set(name,callback),removeEventListener:name=>documentListeners.delete(name)};
const task=new AsyncFunction('document','createTransitionRenderer','requestAnimationFrame','cancelAnimationFrame','MutationObserver','matchMedia','performance','dioxus',gallerySource)(
  document,()=>{contexts++;return {render:()=>{draws++;return {};},dispose:()=>released++};},callback=>{frames.set(1,callback);return 1;},id=>frames.delete(id),
  class{constructor(callback){observer=callback;}observe(_,options){observed=true;observerOptions=options;}disconnect(){observed=false;}},()=>({matches:reduced}),{now:()=>0},{recv:()=>new Promise(resolve=>receive=resolve)});
assert.equal(contexts,1,'All samples must share a context');assert(observed);assert.equal(frames.size,0,'Idle cards must not run animation loops');
listeners.get('pointerover')({target:cards[1]});assert.equal(frames.size,1);frames.get(1)(750);
documentListeners.get('visibilitychange')();assert.equal(frames.size,0,'Hidden documents stop samples');
reduced=true;listeners.get('focusin')({target:cards[2]});assert.equal(frames.size,0,'Reduced motion disables animated samples');
const beforeScan=draws;observer();assert.equal(contexts,1,'Filtering categories must reuse the renderer');
assert.equal(draws,beforeScan,'Unrelated DOM mutations must not redraw unchanged samples');
assert.deepEqual(observerOptions.attributeFilter,['data-transition-kind']);
cards[1].dataset.transitionKind='slide_left';observer();assert.equal(draws,beforeScan+1,'Changing the selected transition redraws its sample');
receive({stop:true});await task;assert.equal(released,1);assert.equal(listeners.size,0);assert.equal(documentListeners.size,0);assert(!observed);assert.equal(frames.size,0);
console.log('PASS: gallery uses one context, idles without RAF, respects reduced motion, pauses on visibility changes, and releases listeners/observers.');

let timelineRoot,stopTimeline,timelineReleased=0,timelineDraws=0;
const timelineTask=new AsyncFunction('document','createTransitionRenderer','requestAnimationFrame','cancelAnimationFrame','MutationObserver','matchMedia','performance','dioxus',
  `const keliosTransitionGalleryRoot='#editor-timeline';\n${gallerySource}`)(
  {...document,querySelector:selector=>{timelineRoot=selector;return gallery;}},
  ()=>({render:()=>{timelineDraws++;return {};},dispose:()=>timelineReleased++}),()=>1,()=>{},
  class{observe(){}disconnect(){}},()=>({matches:true}),{now:()=>0},{recv:()=>new Promise(resolve=>stopTimeline=resolve)});
assert.equal(timelineRoot,'#editor-timeline');assert.equal(timelineDraws,16);
stopTimeline({stop:true});await timelineTask;assert.equal(timelineReleased,1);assert.equal(listeners.size,0);
const tracks=readFileSync(new URL('../src/app/features/editor/editor_timeline_tracks.rs',import.meta.url),'utf8');
assert.match(tracks,/if let Some\(effect\)=effect\s*\{\s*canvas\s*\{[^}]*"data-transition-kind":effect\.kind\.key\(\)/);
assert.match(tracks,/\}\s*else\s*\{\s*Plus \{size:12/);
assert.match(tracks,/effect\.kind\.label\(\)/);
console.log('PASS: timeline samples use their own scoped shared renderer, retain plus for empty cuts, identify the effect, and clean up on unmount.');
