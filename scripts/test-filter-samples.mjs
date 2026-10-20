import {readEditorCssSources} from './read-editor-css-sources.mjs';
import {readEditorPanelSources} from './read-editor-panel-sources.mjs';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
const colors=readFileSync(new URL('../assets/thumbnail-colors.js',import.meta.url),'utf8');
const code=colors+'\n'+readFileSync(new URL('../assets/filter-samples.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
const lut=[];for(let b=0;b<17;b++)for(let g=0;g<17;g++)for(let r=0;r<17;r++)lut.push(Math.round(r/16*255),Math.round(g/16*255),Math.round(b/16*255),255);
const neutral={enabled:true,sharpness:0,grain:0,vignette:0};
const expectedColors=new Function(colors+'\nreturn thumbnailColors;')();
function harness(lazy=true){
  const canvases=new Map(),images=[],timers=[],deadlines=new Set(),observed=new Set();let visibility,observerCount=0;
  const pixels=(w,h)=>Uint8ClampedArray.from({length:w*h*4},(_,i)=>i%4===3?255:(i*37)%256);
  function canvas(id,w=3,h=3){
    const value={width:w,height:h,paints:0,fallbacks:0,attributes:{}};
    value.setAttribute=(name,value_)=>value.attributes[name]=value_;
    value.closest=()=>({setAttribute:(name,value_)=>value.attributes[name]=value_});
    value.getContext=()=>({drawImage(){},fillRect(){value.fallbacks++;},fillText(){},
      getImageData:()=>({data:pixels(value.width,value.height)}),
      createImageData:(w,h)=>({data:new Uint8ClampedArray(w*h*4)}),
      putImageData:image=>{if(value.recordPixels!==false)value.output=Array.from(image.data);value.paints++;}});
    canvases.set(id,value);return value;
  }
  const sandbox={performance,
    setTimeout:(fn,delay)=>{if(delay){deadlines.add(fn);return fn;}timers.push(fn);return fn;},clearTimeout:fn=>deadlines.delete(fn),
    document:{getElementById:id=>canvases.get(id),createElement:()=>canvas(Symbol())},
    Image:class{constructor(){this.naturalWidth=320;this.naturalHeight=180;images.push(this);}removeAttribute(){this.released=true;}},
    ...(lazy?{IntersectionObserver:class{constructor(fn){visibility=fn;observerCount++;}observe(c){observed.add(c);}unobserve(c){observed.delete(c);}}}:{})};
  const micro=async()=>{for(let i=0;i<8;i++)await Promise.resolve();};
  async function drain(){for(let i=0;i<20000;i++){await micro();if(!timers.length)return;timers.shift()();}throw new Error('queue did not settle');}
  function start(){let receive;const requests=[];const bridge={recv:()=>new Promise(resolve=>receive=resolve),send:request=>requests.push(request)};
    const done=new AsyncFunction('globalThis','document','Image','dioxus','IntersectionObserver','setTimeout','clearTimeout',code)(
      sandbox,sandbox.document,sandbox.Image,bridge,sandbox.IntersectionObserver,sandbox.setTimeout,sandbox.clearTimeout);
    return {requests,send:async config=>{
      if(config.cards?.some(card=>typeof card==='object')){
        receive({catalog:config.cards});await micro();config={...config,cards:config.cards.map(card=>card.id)};
      }
      receive(config);await micro();
    },stop:async()=>{receive({stop:true});await done;}};
  }
  return {canvas,canvases,images,start,drain,micro,timers,pixels,
    visible:(...values)=>visibility(values.map(target=>({target,isIntersecting:true}))),
    hidden:target=>visibility([{target,isIntersecting:false}]),
    stats:()=>sandbox.__keliosFilterSamples.diagnostics(),observed,deadlines,observers:()=>observerCount};
}
const card=(id,extra={})=>({...neutral,lut,id,...extra,cache_key:JSON.stringify(extra)});
// Real lazy-table protocol: no LUT generation for offscreen cards. Skeletons
// are independent and one ready card must not wait for the rest of the gallery.
const demand=harness(),demandPanel=demand.start();
const demandCards=Array.from({length:70},(_,i)=>{
  demand.canvas(`demand-${i}`);
  return {id:`demand-${i}`,preset_id:`preset-${i}`,enabled:true,cache_key:{preset:i}};
});
await demandPanel.send({source:'demand-source',cards:demandCards});
assert.equal(demandPanel.requests.length,0);assert.equal(demand.images.length,0);
assert.equal(demand.canvases.get('demand-69').attributes['data-sample-state'],'loading');
const d0=demand.canvases.get('demand-0'),d1=demand.canvases.get('demand-1');
demand.visible(d0,d1);demand.images[0].onload();await demand.micro();
assert.equal(demandPanel.requests.length,1,'Only the next visible preview requests its color table');
assert.equal(d0.attributes['data-sample-state'],'loading-visible');
await demandPanel.send({prepared:demandPanel.requests[0].prepare,config:card('demand-0')});await demand.drain();
assert.equal(d0.attributes['data-sample-state'],'ready');assert.equal(d0.attributes['aria-busy'],'false');
assert.equal(d1.attributes['data-sample-state'],'loading-visible');
assert.equal(demandPanel.requests.length,2);
await demandPanel.send({prepared:demandPanel.requests[1].prepare,config:card('demand-1')});await demand.drain();
assert.equal(d1.paints,1);assert.equal(demand.stats().tables,2);
assert.equal(demandPanel.requests.length,2,'The other 68 filters must not prepare color tables');
assert.deepEqual(d0.output,Array.from(expectedColors(demand.pixels(3,3),3,3,[card('demand-0')])));
await demandPanel.send({source:'different-source',cards:demandCards});demand.visible(d0,d1);
demand.images.at(-1).onload();await demand.drain();
assert.equal(demandPanel.requests.length,2,'Prepared color tables are reused across source changes');
await demandPanel.stop();assert.equal(demand.deadlines.size,0);
// Closing an owner awaiting Rust preparation releases the shared queue, so
// another open gallery keeps loading rather than waiting for a dead response.
const cancelled=harness(),cancelPanel=cancelled.start(),nextPanel=cancelled.start();
const ca=cancelled.canvas('cancel-a'),cb=cancelled.canvas('cancel-b');
await cancelPanel.send({source:'cancel-source',cards:[{id:'cancel-a',preset_id:'a',enabled:true,cache_key:'a'}]});
cancelled.visible(ca);cancelled.images[0].onload();await cancelled.micro();
assert.equal(cancelPanel.requests.length,1);
await nextPanel.send({source:'cancel-source',cards:[{id:'cancel-b',preset_id:'b',enabled:true,cache_key:'b'}]});
cancelled.visible(cb);await cancelPanel.stop();await cancelled.drain();
assert.equal(nextPanel.requests.length,1,'Closing the old gallery unblocks the next one');
const timedOut=[...cancelled.deadlines][0];assert(timedOut);timedOut();await cancelled.drain();
assert.equal(cb.attributes['data-sample-state'],'error');assert.equal(cb.attributes['aria-busy'],'false');
await nextPanel.send({source:'retry-source',cards:[{id:'cancel-b',preset_id:'b',enabled:true,cache_key:'b'}]});
cancelled.visible(cb);cancelled.images.at(-1).onload();await cancelled.micro();
assert.equal(nextPanel.requests.length,2);
assert.notEqual(nextPanel.requests[0].prepare,nextPanel.requests[1].prepare,'Retry request tokens must never be reused');
await nextPanel.send({prepared:nextPanel.requests[0].prepare,config:card('cancel-b')});await cancelled.micro();
assert.equal(cb.attributes['data-sample-state'],'loading-visible','A late old reply must not resolve the new request');
await nextPanel.send({prepared:nextPanel.requests[1].prepare,config:card('cancel-b')});await cancelled.drain();
assert.equal(cb.attributes['data-sample-state'],'ready');
await nextPanel.stop();assert.equal(cancelled.deadlines.size,0);
const h=harness(),a=h.canvas('a'),b=h.canvas('b');
const panel=h.start();await panel.send({source:'first',cards:[card('a'),card('b',{grain:0.2})]});
assert.equal(h.images.length,0,'Offscreen cards do no image work');
h.visible(a,b);assert.equal(h.images.length,1);h.images[0].onload();await h.drain();
assert.equal(h.images.length,1,'All presets share one source decode');
assert.deepEqual(a.output,Array.from(expectedColors(h.pixels(3,3),3,3,[card('a')])));
assert.deepEqual(b.output,Array.from(expectedColors(h.pixels(3,3),3,3,[card('b',{grain:0.2})])));
const completed=h.stats().completed;h.hidden(a);h.visible(a);await h.drain();
assert.equal(h.stats().completed,completed,'Completed cards survive scrolling');
await panel.send({source:'first',cards:[]});assert.equal(h.observed.size,0);
await panel.send({source:'first',cards:[card('a')]});h.visible(a);await h.drain();
assert.equal(h.stats().cacheHits,1,'Searching back reuses samples');
const floating=h.start();const c=h.canvas('c');
await floating.send({source:'first',cards:[card('c')]});h.visible(c);await h.drain();
assert.equal(h.observers(),1,'Concurrent galleries share one observer');assert.equal(h.images.length,1);
await panel.stop();assert.equal(h.stats().clients,1);assert(h.observed.has(c));
await floating.stop();assert.equal(h.observed.size,0);assert.equal(h.stats().clients,0);
const reopened=h.start();await reopened.send({source:'first',cards:[card('a')]});h.visible(a);await h.drain();
assert.equal(h.images.length,1,'Reopening reuses decoded source and sample caches');
// Stale source loads and work already in progress cannot publish after replace.
await reopened.send({source:'old',cards:[card('a')]});h.visible(a);const stale=h.images.at(-1),late=stale.onload;
await reopened.send({source:'new',cards:[card('a')]});h.visible(a);await h.micro();
assert(stale.released);assert.equal(stale.onload,null);late();assert.equal(a.paints,3);
h.images.at(-1).onload();await h.drain();assert.equal(a.paints,4);
await reopened.stop();
const sliced=harness(false),large=sliced.canvas('large',192,108),p=sliced.start();
await p.send({source:'creative',cards:[card('large',{sharpness:0.4,grain:0.2,vignette:0.85})]});
sliced.images[0].onload();await sliced.micro();
assert.equal(large.paints,0,'Processing yields before a full thumbnail finishes');
await p.send({source:'replacement',cards:[card('large',{grain:0.1})]});await sliced.drain();
assert.equal(large.paints,0,'Cancelled pixel batches never paint');
sliced.images.at(-1).onload();await sliced.drain();
assert.deepEqual(large.output,Array.from(expectedColors(sliced.pixels(192,108),192,108,[card('large',{grain:0.1})])));
await p.stop();
// No-IntersectionObserver fallback and every creative control retain pixel parity.
for(const creative of [{sharpness:0.4},{grain:0.2},{vignette:0.85}]){
  const test=harness(false),target=test.canvas('test'),owner=test.start(),config=card('test',creative);
  await owner.send({source:'sample',cards:[config]});test.images[0].onload();await test.drain();
  assert.deepEqual(target.output,Array.from(expectedColors(test.pixels(3,3),3,3,[config])));await owner.stop();
}
// Missing/failed/timed-out sources must settle without retrying once per card.
const failures=harness(false),f1=failures.canvas('f1'),f2=failures.canvas('f2'),failurePanel=failures.start();
await failurePanel.send({source:null,cards:[card('f1')]});await failures.drain();assert.equal(f1.fallbacks,1);
await failurePanel.send({source:'broken',cards:[card('f1'),card('f2')]});
failures.images[0].onerror();await failures.drain();
assert.equal(failures.images.length,1);assert.equal(f2.fallbacks,1);assert.equal(failures.deadlines.size,0);
await failurePanel.send({source:'timeout',cards:[card('f1')]});
[...failures.deadlines][0]();await failures.drain();assert.equal(f1.fallbacks,3);
await failurePanel.stop();assert.equal(failures.deadlines.size,0);
// Cache limits are byte bounded, not an unbounded store of all project sources.
const bounded=harness(false),boundedPanel=bounded.start();
const many=Array.from({length:210},(_,i)=>{
  bounded.canvas(`cache-${i}`,192,108).recordPixels=false;
  return card(`cache-${i}`,{enabled:false,grain:i/1000});
});
await boundedPanel.send({source:'budget',cards:many});bounded.images[0].onload();await bounded.drain();
assert(bounded.stats().sampleBytes<=16*1024*1024);assert(bounded.stats().samples<210);
const decoded=bounded.images.length;
await boundedPanel.send({source:'budget',cards:[many[0]]});await bounded.drain();
assert.equal(bounded.images.length,decoded,'Evicted samples can reuse the source cache');
for(let i=0;i<55;i++){
  await boundedPanel.send({source:`source-${i}`,cards:[many[0]]});bounded.images.at(-1).onload();await bounded.drain();
}
assert(bounded.stats().sourceBytes<=4*1024*1024);await boundedPanel.stop();
// Controlled CPU/queue benchmark (not a browser layout or real-project test).
// Seventy cards exist; only twelve intersect the viewport/buffer.
const bench=harness(),configs=Array.from({length:70},(_,i)=>{
  bench.canvas(`bench-${i}`,192,108).recordPixels=false;
  return card(`bench-${i}`,{grain:i/350,sharpness:i/200,vignette:i/100});
});
let baselineMax=0;
for(const config of configs.slice(0,12)){
  const start=performance.now();expectedColors(bench.pixels(192,108),192,108,[config]);
  baselineMax=Math.max(baselineMax,performance.now()-start);
}
const cold=bench.start();await cold.send({source:'benchmark',cards:configs});
const visible=configs.slice(0,12).map(config=>bench.canvases.get(config.id));
const coldStart=performance.now();bench.visible(...visible);bench.images[0].onload();await bench.drain();
const coldMs=performance.now()-coldStart,metrics=bench.stats();
assert.equal(metrics.decodes,1);assert.equal(metrics.completed,12);
assert(metrics.slices>12,'Production-sized thumbnails must yield in multiple batches');
await cold.stop();const warm=bench.start();await warm.send({source:'benchmark',cards:configs});
const warmStart=performance.now();bench.visible(...visible);await bench.drain();const warmMs=performance.now()-warmStart;
assert.equal(bench.stats().decodes,1);assert.equal(bench.stats().completed,12);assert.equal(bench.stats().cacheHits,12);
await warm.stop();
console.log(JSON.stringify({benchmark:'synthetic 70-card gallery, 12 visible, 192x108',
  baselineMaxUninterruptedMs:+baselineMax.toFixed(2),maxQueuedSliceMs:+metrics.maxSliceMs.toFixed(2),
  coldCpuQueueMs:+coldMs.toFixed(2),warmCpuQueueMs:+warmMs.toFixed(2),
  sourceDecodes:metrics.decodes,completedSamples:metrics.completed,cacheHits:bench.stats().cacheHits}));
const catalog=JSON.parse(readFileSync(new URL('../assets/filter-presets-64.json',import.meta.url),'utf8'));
assert.equal(catalog.presets.length,64);assert.equal(new Set(catalog.presets.map(preset=>preset.id)).size,64);
const ui=readEditorPanelSources();
const filters=readFileSync(new URL('../src/app/features/editor/editor_video_adjustments.rs',import.meta.url),'utf8');
assert(filters.includes('.map(|preset|adjustment_config(preset.settings))'),'Requested samples must receive all render settings');
assert(filters.includes('map(filter_sample_descriptor)'),'Mount must use cheap descriptors rather than color tables');
assert(filters.includes('next_animation_frame().await;next_animation_frame().await;'),'Lazy color tables must yield a paint before preparation');
assert(!filters.includes('fn FilterSample('),'Cards must not create independent processing runtimes');
assert(filters.includes('use_filter_gallery(sample_namespace.clone(),thumbnail)'),'One gallery subscription must own all sample cards');
assert(filters.includes('filter(|preset|preset.category==category)'),'Each named category must show only its presets');
assert(!filters.includes('Search filters')&&!filters.includes('Filters apply to')&&!filters.includes('Filters apply only to'),'Removed filter instructions and search must not return');
assert(filters.includes('class:"editor-filter-category"'),'Presets must be displayed in category sections');
assert(!filters.includes('aria_label:"Filter scope"') && !filters.includes('aria_label:"Filter category"'),'Scope and category dropdowns must not return');
for(const name of ['filters','transitions','enhance'])assert(ui.includes(`active_tool() == "${name}"`));
const css=readEditorCssSources();
assert(filters.includes('class:"editor-filter-skeleton"'),'Filter previews need individual skeleton placeholders');
assert(css.includes('canvas[data-sample-state="loading-visible"] + .editor-filter-skeleton'),'Only visible loading cards animate');
assert(css.includes('prefers-reduced-motion:reduce'),'Skeleton shimmer must respect reduced motion');
assert.doesNotMatch(css,/^\.editor-filter-category\s*\{[^}]*border-top/m,'The first filter category must not have a top divider');
assert.match(css,/\.editor-filter-category\s*\+\s*\.editor-filter-category\s*\{[^}]*border-top:1px solid var\(--line\)/,'Preserve separators between subsequent filter categories');
assert.match(css,/\.editor-filter-grid\s*\{[^}]*grid-template-columns:repeat\(2,minmax\(0,1fr\)\)/,'Sidebar and floating filter galleries share two larger cards per row');
const resetRule=css.match(/\.editor-adjustment-group-heading button\s*\{([^}]+)\}/)?.[1];
assert(resetRule,'Group reset styling must exist');
assert.match(resetRule,/flex:\s*0 0 auto\s*;/,'Reset must not inherit the global growing button flex');
assert.match(resetRule,/margin-left:\s*auto\s*;/,'Reset must stay at the right edge of the group heading');
if(process.argv[2]){
  const publicDir=resolve(process.argv[2]);
  const html=readFileSync(resolve(publicDir,'index.html'),'utf8');
  const wasm=readFileSync(resolve(publicDir,'wasm/kelios-ui_bg.wasm'));
  for(const marker of ['progressive-skeletons','editor-filter-skeleton','pendingTables','tableRequestSequence']){
    assert(wasm.includes(Buffer.from(marker)),`Stale frontend: compiled filter gallery lacks ${marker}`);
  }
  const stylesheet=[...html.matchAll(/href="([^"]*01-effects[^"?]*\.css)(?:[^"]*)"/g)][0]?.[1];
  assert(stylesheet,'Packaged filter stylesheet must be linked before first paint');
  const packaged=readFileSync(resolve(publicDir,stylesheet.replace(/^\.?\//,'').replace(/^\.?\//,'')),'utf8');
  for(const marker of ['editor-filter-skeleton','loading-visible','filter-skeleton-shimmer','prefers-reduced-motion']){
    assert(packaged.includes(marker),`Packaged skeleton CSS lacks ${marker}`);
  }
  assert.match(packaged,/\.editor-filter-card\.selected \.editor-filter-sample-frame\s*\{[^}]*outline:/,
    'Selection outline belongs outside the clipped skeleton frame');
  console.log('PASS: actual WASM and packaged CSS contain progressive skeleton loading.');
}
console.log('PASS: shared gallery renderer, bounded caches, batching, lazy visibility, cancellation, pixel parity, and separate effect panels.');
