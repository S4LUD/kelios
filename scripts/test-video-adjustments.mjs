// Runtime lifecycle checks, not a substitute for hardware WebGL/WebView QA.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
const source = await readFile(new URL('../assets/video-adjustments.js', import.meta.url), 'utf8');
const panel = await readFile(new URL('../src/app/features/editor/editor_video_adjustments.rs', import.meta.url), 'utf8');
assert(panel.includes('VideoAdjustmentProperty::ALL.into_iter().filter('));
for(const group of ['White Balance','Tone','Creative']) assert(panel.includes(`"${group}"`));
assert(!panel.includes('details {'),'Enhance must display all adjustments without collapsible groups');
assert(!panel.includes('open_section'));
// Keep the three implementations on the same hash, strength and blend curve.
const spatial=await readFile(new URL('../crates/kelios-project/src/video_adjustments.rs',import.meta.url),'utf8');
const thumbnails=await readFile(new URL('../assets/thumbnail-colors.js',import.meta.url),'utf8');
const encode=await readFile(new URL('../crates/kelios-encode/src/editor_video_adjustments.rs',import.meta.url),'utf8');
for(const code of [source,spatial,thumbnails]) {
  for(const constant of ['0x68bc21eb','0x7feb352d','0x846ca68b'])assert(code.includes(constant),'All grain renderers must share the deterministic pixel hash');
  assert(!code.includes('% 65521'),'Do not restore the repeating noise lattice');
}
assert(panel.includes('"grain":f64::from(settings.grain)/100.0*0.20'));
assert(spatial.includes('* f64::from(self.grain) / 100.0 * 0.20 * 255.0'));
assert(source.includes('base + noise * 4.0 * base * (1.0 - base)'));
assert(thumbnails.includes('base+noise*4*(base/255)*(1-base/255)'));
assert(encode.includes("all_expr='A+(B-128)*4*(A/255)*(1-A/255)'"));
assert(encode.includes('{kind}-v3-'),'Old generated spatial textures must not be reused');
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;

function fixture({ unsupported = false } = {}) {
  let draws = 0, uploads = 0, contexts = 0, deleted = 0, id = 0,presented=0;
  const frames = new Map(), messages = [], queue = [], listeners=new Map(), decodedFrames=new Map(), stageClasses=new Set();
  let waiter;
  const gl = new Proxy({
    getShaderParameter: () => true, getProgramParameter: () => true,
    getAttribLocation: () => 0, getUniformLocation: (_, name) => name,
    getParameter: () => 8192, getError: () => 0, NO_ERROR: 0,
    checkFramebufferStatus: () => 'FRAMEBUFFER_COMPLETE',
    isContextLost: () => false,
    drawArrays: () => draws++, texImage2D: () => uploads++,
    deleteTexture: () => deleted++,
  }, { get(target, key) {
    if (key in target) return target[key];
    if (key.startsWith('create')) return () => ({});
    if (key.toUpperCase() === key) return key;
    return () => {};
  } });
  const canvas = { isConnected: true, width: 0, height: 0, style: {setProperty(name,value){this[name]=value;}},
    parentElement:{classList:{toggle:(name,enabled)=>{if(enabled)stageClasses.add(name);else stageClasses.delete(name);}}},
    getContext: name=>{assert.equal(name,'2d','Visible presentation must not be the mutable GPU work buffer');return {drawImage:()=>presented++};},addEventListener:()=>{},
  };
  const processing={width:0,height:0,
    getContext: (name, options) => {
      assert.equal(name,'webgl2');
      contexts++;
      assert.equal(options.preserveDrawingBuffer, true, 'Paused frames must remain readable');
      return unsupported ? null : gl;
    }, addEventListener: () => {},
  };
  const media = { id: 'slot-a', videoWidth: 1920, videoHeight: 1080,
    readyState: 4, currentTime: 0, currentSrc: 'recording.mp4', style: { cssText: 'transform:scale(1)',getPropertyValue:name=>name==='transform'?'scale(1)':'' },
    addEventListener:(name,callback)=>listeners.set(name,callback),removeEventListener:name=>listeners.delete(name) };
  const classes = new Set();
  const document = { documentElement: {classList: {contains: name => classes.has(name),remove:name=>classes.delete(name)}},
    createElement:()=>processing,getElementById: () => canvas, querySelector: () => media };
  const dioxus = { send: message => messages.push(message), recv: () => {
    if (queue.length) return Promise.resolve(queue.shift());
    return new Promise(resolve => { waiter = resolve; });
  } };
  const task = new AsyncFunction('document', 'dioxus', 'requestAnimationFrame', 'cancelAnimationFrame', source)(
    document, dioxus, callback => { frames.set(++id, callback); return id; }, frame => frames.delete(frame));
  return {
    canvas, processing,media, messages, task, classes,stageClasses,listeners,
    get presented(){return presented;},
    enableDecodedCallbacks(){media.requestVideoFrameCallback=callback=>{decodedFrames.set(++id,callback);return id;};media.cancelVideoFrameCallback=id=>decodedFrames.delete(id);},
    decoded(){const [id,callback]=decodedFrames.entries().next().value;decodedFrames.delete(id);callback();},
    event(name){listeners.get(name)?.();},
    get decodedPending(){return decodedFrames.size;},
    get draws() { return draws; }, get uploads() { return uploads; }, get contexts() { return contexts; }, get deleted() { return deleted; },
    async send(config) {
      if (waiter) { const resolve = waiter; waiter = undefined; resolve(config); } else queue.push(config);
      await Promise.resolve(); await Promise.resolve();
    },
    frame() { const [frame, callback] = frames.entries().next().value; frames.delete(frame); callback(); },
  };
}

const config = { enabled: true, lut: new Array(17*17*17*4).fill(255), sharpness: 0.25, grain: 0.02, vignette: 0.2 };
const normal = fixture();
await normal.send({ ...config, enabled: false });
assert.equal(normal.contexts, 0, 'Neutral recordings must not need GPU filtering');
await normal.send(config); normal.frame();
assert.equal(normal.draws, 1); assert.equal(normal.canvas.style.display, 'block');
normal.frame(); assert.equal(normal.draws, 1, 'Paused frames must not be uploaded repeatedly');
await normal.send({ ...config, sharpness: 0.5 }); normal.frame();
assert.equal(normal.contexts, 1, 'A slider update must reuse the GPU runtime');
assert.equal(normal.draws, 2);
normal.media.currentTime = 1; normal.frame(); assert.equal(normal.draws, 3);
await normal.send({ ...config, enabled: false }); normal.frame();
assert.equal(normal.canvas.style.display, 'none', 'Reset must reveal untouched media');
assert.equal(normal.draws, 3);
await normal.send({ stop: true }); await normal.task;
assert.equal(normal.deleted, 2, 'Unmount must release both GPU textures');

const missing = fixture({ unsupported: true });
await missing.send(config);
assert.match(missing.messages[0], /require WebGL 2/);
assert.equal(missing.canvas.style.display, 'none');
await missing.send({ stop: true }); await missing.task;

const removed = fixture();
await removed.send(config); removed.canvas.isConnected = false; removed.frame();
assert.equal(removed.deleted, 2);
await removed.send({ stop: true }); await removed.task;
const scoped=fixture();
scoped.media.dataset={clipId:'one'};
await scoped.send({...config,track_enabled:false,clip_filters:{one:{...config,sharpness:0.1}}});scoped.frame();
assert.equal(scoped.draws,2,'Clip and track are separate ordered passes, never merged slider values');
scoped.media.dataset.clipId='two';scoped.frame();
assert.equal(scoped.canvas.style.display,'none','Unadjusted clips must not inherit another clip filter');
await scoped.send({stop:true});await scoped.task;
assert.equal(scoped.deleted,4,'Scoped passes must release intermediate and LUT textures');

const scrub=fixture();scrub.enableDecodedCallbacks();scrub.classes.add('native-editor-active');
scrub.media.readyState=1;
await scrub.send(config);scrub.frame();
assert(!scrub.stageClasses.has('editor-filter-preview-active'),'Do not blank the existing video before the first filtered frame is ready');
assert.equal(scrub.draws,0);
scrub.media.readyState=4;scrub.event('loadeddata');
assert.equal(scrub.draws,1,'A decoded first frame must render without waiting for another RAF');
assert(!scrub.classes.has('native-editor-active'),'A completed filtered presentation must close the native raw-video aperture');
assert.equal(scrub.canvas.style.display,'block');
for(const time of [1,2,3,4,0]){
  scrub.media.currentTime=time;scrub.media.seeking=true;scrub.media.readyState=1;scrub.event('seeking');scrub.frame();
  assert.equal(scrub.canvas.style.display,'block','Keep the filtered buffer throughout rapid seeks and end-to-start replay');
  assert(scrub.stageClasses.has('editor-filter-preview-active'));
  assert.equal(scrub.draws,1,'Never upload unavailable or stale frames during seeks');
}
scrub.media.seeking=false;scrub.media.readyState=4;scrub.event('seeked');
assert.equal(scrub.draws,2,'Paused seek completion must repaint even if rVFC has not advanced yet');
scrub.decoded();assert.equal(scrub.draws,3,'Decoder callbacks must update the filter before presentation');
scrub.frame();assert.equal(scrub.draws,3,'RAF must not repeat an already decoded upload');
assert.equal(scrub.decodedPending,1);
await scrub.send({...config,enabled:false});scrub.frame();
assert(!scrub.stageClasses.has('editor-filter-preview-active'),'Reset must restore normal source presentation');
await scrub.send({stop:true});await scrub.task;
assert.equal(scrub.listeners.size,0);assert.equal(scrub.decodedPending,0);

const handoff=fixture();handoff.media.dataset={clipId:'first'};
await handoff.send({...config,track_enabled:false,clip_filters:{first:config,second:config}});handoff.frame();
handoff.media.dataset.clipId='second';handoff.media.readyState=1;handoff.frame();
assert.equal(handoff.canvas.style.display,'block','Filtered clip handoffs retain a filtered buffer while decoding');
handoff.media.readyState=4;handoff.event('seeked');assert.equal(handoff.draws,4,'Clip identity must invalidate both filter passes');
handoff.media.dataset.clipId='unfiltered';handoff.frame();assert.equal(handoff.canvas.style.display,'none');assert(!handoff.stageClasses.has('editor-filter-preview-active'));
await handoff.send({stop:true});await handoff.task;

const switching=fixture();await switching.send(config);
assert.equal(switching.presented,1,'Initial filter must present in the configuration task, not a later RAF');
const visibleWidth=switching.canvas.width;
switching.media.readyState=1;switching.media.seeking=true;
await switching.send({...config,sharpness:0.7});
assert.equal(switching.presented,1,'Keep the previous filtered image while the decoder is pending');
assert.equal(switching.canvas.style.display,'block');assert(switching.stageClasses.has('editor-filter-preview-active'));
switching.media.readyState=4;switching.media.seeking=false;switching.event('seeked');
assert.equal(switching.presented,2);
await switching.send({...config,sharpness:0.4});assert.equal(switching.presented,3,'Filter-to-filter switches publish complete frames synchronously');
assert.equal(switching.canvas.width,visibleWidth);
assert.equal(switching.contexts,1);
assert.equal(switching.canvas.style.transition,'none','Source opacity transitions must not fade filter presentation');
const visibleCount=switching.presented;
const helper=switching.canvas.keliosAdjustments.drawMedia({...switching.media,id:'transition-helper',videoWidth:640,videoHeight:360});
assert.equal(helper,switching.processing);assert.equal(switching.presented,visibleCount,'Transition helper processing must not replace the visible filtered image');
assert.equal(switching.canvas.width,visibleWidth,'Helper resize must not clear the visible frame');
await switching.send({stop:true});await switching.task;
console.log('Video adjustment runtime lifecycle checks passed. Hardware shader rendering is not covered.');
