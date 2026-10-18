import {readEditorTrackSources} from './read-editor-panel-sources.mjs';
// Behavioral decoder/queue/cache tests with synthetic pixels. No user media.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const colors=read('assets/thumbnail-colors.js'), script=read('assets/timeline-thumbnails.js');
const nodes=new Map(), videos=[];
let seekDelay=0,failVideo=false;
class Video extends EventTarget {
  constructor(){super();this.readyState=0;this.videoWidth=1920;this.videoHeight=1080;this.duration=20;this.time=0;this.seeking=false;this.seeks=[];this.stopped=false;}
  set src(value){this.source=value;this.readyState=0;this.time=0;}
  load(){if(!this.source)return;queueMicrotask(()=>{if(failVideo){this.dispatchEvent(new Event('error'));return;}this.readyState=2;this.dispatchEvent(new Event('loadeddata'));});}
  set currentTime(value){this.seeks.push(value);this.seeking=true;setTimeout(()=>{this.time=value;this.seeking=false;this.dispatchEvent(new Event('seeked'));},seekDelay);}
  get currentTime(){return this.time;}
  pause(){this.stopped=true;}
  removeAttribute(){this.source='';this.readyState=0;}
}
class Canvas {
  constructor(){this.style={};this.patches=[];this.presentations=0;this.copies=[];}
  getBoundingClientRect(){return {width:576,height:54,top:200,bottom:254,left:0,right:576};}
  getContext(){return {
    drawImage:(media,...args)=>{this.copies.push({media,args});if(media instanceof Canvas){this.patches=media.patches.slice();this.presentations++;}else this.value=media instanceof Video?Math.round(media.currentTime*10):77;},
    getImageData:()=>({data:new Uint8ClampedArray(Array.from({length:96*54*4},(_,i)=>i%4===3?255:this.value)),width:96,height:54}),
    putImageData:(pixels,x)=>{this.patches[x/96]=pixels.data[0];}
  };}
}
class Picture extends EventTarget {
  set src(value){this.source=value;queueMicrotask(()=>{this.complete=true;this.naturalWidth=192;this.naturalHeight=108;this.dispatchEvent(new Event('load'));});}
  removeAttribute(){this.source='';}
}
const context=vm.createContext({console,Event,AbortController,Uint8ClampedArray,Image:Picture,
  ImageData:class {constructor(data,width,height){Object.assign(this,{data,width,height});}},
  innerWidth:1200,innerHeight:800,setTimeout,clearTimeout,
  document:{createElement:type=>{if(type==='video'){const video=new Video();videos.push(video);return video;}return new Canvas();},getElementById:id=>nodes.get(id)}
});
vm.runInContext(colors+'\n'+script.slice(0,script.indexOf('const runtime='))+'\nglobalThis.make=createTimelineThumbnails;globalThis.color=thumbnailColors;',context);
const lut=fn=>{const data=[];for(let b=0;b<17;b++)for(let g=0;g<17;g++)for(let r=0;r<17;r++)data.push(...fn([r,g,b].map(v=>Math.round(v*255/16))),255);return data;};
const identity={enabled:true,lut:lut(rgb=>rgb),sharpness:0,grain:0,vignette:0};
// Real CPU pixel checks: stable neutral noise, clean shadows/highlights, and
// subdued triangular midtone grain. No browser or user media is opened.
const grainStage={...identity,grain:0.20};
const grainSize=128,grainPixels=grainSize*grainSize;
const flat=value=>new Uint8ClampedArray(Array.from({length:grainPixels*4},(_,i)=>i%4===3?255:value));
for(const value of [0,255]) {
  const input=flat(value);
  assert.deepEqual(Array.from(context.color(input,grainSize,grainSize,[grainStage])),Array.from(input),'Grain must preserve pure black/white');
}
const mid=flat(128),midStage={...grainStage,lut:lut(()=>[128,128,128])};
const grained=context.color(mid,grainSize,grainSize,[midStage]);
assert.deepEqual(Array.from(grained),Array.from(context.color(mid,grainSize,grainSize,[midStage])),'Repeated frames must keep the same noise');
let noiseSum=0,shadowEnergy=0,midEnergy=0;
const dark=context.color(flat(8),grainSize,grainSize,[{...grainStage,lut:lut(()=>[8,8,8])}]);
for(let i=0;i<grained.length;i+=4) {
  const delta=grained[i]-128;
  assert(Math.abs(delta)<=51);
  assert.equal(grained[i],grained[i+1]);assert.equal(grained[i],grained[i+2]);
  assert.equal(grained[i+3],255);
  noiseSum+=delta;midEnergy+=Math.abs(delta);shadowEnergy+=Math.abs(dark[i]-8);
}
assert(Math.abs(noiseSum/grainPixels)<0.5,'Noise must not bias brightness');
assert(midEnergy/grainPixels>15,'100% grain must be clearly visible, not merely change a few pixel values');
assert(shadowEnergy<midEnergy*0.2,'Dark pixels must not acquire a dusty overlay');
let scaledEnergy=0;
for(let y=0;y<grainSize;y+=4)for(let x=0;x<grainSize;x+=4) {
  let block=0;
  for(let dy=0;dy<4;dy++)for(let dx=0;dx<4;dx++)block+=grained[((y+dy)*grainSize+x+dx)*4]-128;
  scaledEnergy+=Math.abs(block/16);
}
assert(scaledEnergy/(grainPixels/16)>3,'Maximum grain must survive a 4:1 preview downscale');
let previousEnergy=0;
for(const strength of [0,0.05,0.10,0.20]) {
  const pixels=context.color(mid,grainSize,grainSize,[{...midStage,grain:strength}]);
  let energy=0;
  for(let i=0;i<pixels.length;i+=4)energy+=Math.abs(pixels[i]-128);
  assert(strength===0?energy===0:energy>previousEnergy,'Slider strength must increase visible grain progressively');
  previousEnergy=energy;
}
const white={...identity,lut:lut(()=>[255,255,255])},invert={...identity,lut:lut(rgb=>rgb.map(v=>255-v))};
const pixel=new Uint8ClampedArray([27,38,49,255]);
assert.deepEqual(Array.from(context.color(pixel,1,1,[white,invert])),[0,0,0,255],'Clip adjustment must run before track adjustment');
assert.deepEqual(Array.from(context.color(pixel,1,1,[invert,white])),[255,255,255,255]);
assert.deepEqual(Array.from(context.color(pixel,1,1,[{enabled:false}])),Array.from(pixel));
const vignette=context.color(new Uint8ClampedArray(16*16*4).fill(255),16,16,[{...identity,vignette:.85}]);
assert(vignette[0]<vignette[(8*16+8)*4],'Spatial vignette must affect thumbnails too');
const until=async predicate=>{const deadline=Date.now()+2500;while(!predicate()){assert(Date.now()<deadline,'Thumbnail queue timed out');await new Promise(resolve=>setTimeout(resolve,10));}};
const runtime=context.make(),canvas=new Canvas();nodes.set('clip',canvas);
const base={id:'clip',source:'asset://screen.mp4',image:false,times:[4,5,6,7,8,9],stages:[]};
runtime.submit(base);await until(()=>canvas.presentations===1);
assert.deepEqual(canvas.patches,[40,50,60,70,80,90],'Split filmstrip must decode its own source interval');
assert.equal(videos.length,1,'All clips share one decoder');
const seeks=videos[0].seeks.length;
runtime.submit({...base,stages:[white]});await until(()=>canvas.presentations===2);
assert.equal(videos[0].seeks.length,seeks,'Filter changes reuse cached source frames');
assert.deepEqual(canvas.patches,[255,255,255,255,255,255]);
runtime.submit(base);await until(()=>canvas.presentations===3);
assert.equal(videos[0].seeks.length,seeks,'Completed filtered strips are cached');
const heldOut=new Canvas(),heldIn=new Canvas();nodes.set('held-out',heldOut);nodes.set('held-in',heldIn);
runtime.submit({...base,id:'held-out',times:Array(6).fill(3.9)});
runtime.submit({...base,id:'held-in',times:Array(6).fill(4),stages:[invert]});
await until(()=>heldOut.presentations===1&&heldIn.presentations===1);
assert.deepEqual(heldOut.patches,[39,39,39,39,39,39],'Outgoing transition thumbnail repeats only its retained endpoint');
assert.deepEqual(heldIn.patches,[215,215,215,215,215,215],'Incoming held endpoint retains its clip filter');
assert.equal(videos.length,1,'Transition intervals must reuse the shared decoder');
runtime.remove('held-out');runtime.remove('held-in');
seekDelay=30;
runtime.submit({...base,times:[10,11,12,13,14,15]});
await until(()=>videos[0].seeks.includes(10));
runtime.submit({...base,times:[1,2,3,4,5,6]});
assert.deepEqual(canvas.patches,[40,50,60,70,80,90],'Keep completed pixels while replacements decode');
await until(()=>canvas.presentations===4);
assert.deepEqual(canvas.patches,[10,20,30,40,50,60],'Superseded work must never overwrite newer thumbnails');
runtime.remove('clip');runtime.dispose();assert(videos[0].stopped);assert.equal(videos[0].source,'');
// Codec errors must keep a usable filtered asset fallback, not cache it as video.
failVideo=true;seekDelay=0;
const failed=context.make(),fallbackCanvas=new Canvas();nodes.set('fallback',fallbackCanvas);
failed.submit({...base,id:'fallback',source:'asset://unsupported.mp4',fallback:'asset://poster.png',stages:[white]});
await until(()=>fallbackCanvas.presentations===1);
assert.deepEqual(fallbackCanvas.patches,[255,255,255,255,255,255]);
failed.dispose();
// Hidden tracks do not consume the decoder; an outgoing component cannot cancel
// a replacement with the same DOM id. Disposal aborts pending media waits.
failVideo=false;
const ownership=context.make(),ownedCanvas=new Canvas();nodes.set('owner',ownedCanvas);
ownedCanvas.getBoundingClientRect=()=>({width:0,height:0});
const oldClient=Symbol(),newClient=Symbol();
ownership.submit({...base,id:'owner'},oldClient);
await new Promise(resolve=>setTimeout(resolve,100));
assert.equal(videos.at(-1).source,undefined,'Do not decode hidden tracks');
ownedCanvas.getBoundingClientRect=Canvas.prototype.getBoundingClientRect;
ownership.submit({...base,id:'owner'},newClient);ownership.remove('owner',oldClient);
await until(()=>ownedCanvas.presentations===1);
seekDelay=100;
ownership.submit({...base,id:'owner',times:[10,11,12,13,14,15]},newClient);
await until(()=>videos.at(-1).seeks.includes(10));
ownership.dispose();
await new Promise(resolve=>setTimeout(resolve,120));
assert.equal(ownedCanvas.presentations,1,'Unmount must reject late decode completion');
assert.equal(videos.at(-1).source,'');
let intersect;
context.IntersectionObserver=class {constructor(callback){intersect=callback;}observe(){}unobserve(){}disconnect(){}};
const clipped=context.make(),clippedCanvas=new Canvas();nodes.set('intersect',clippedCanvas);
clipped.submit({...base,id:'intersect'});
await new Promise(resolve=>setTimeout(resolve,100));
assert.equal(videos.at(-1).source,undefined,'Clipped rows must wait for intersection even if their rect is in the viewport');
seekDelay=0;
intersect([{target:{id:'intersect'},isIntersecting:true}]);
await until(()=>clippedCanvas.presentations===1);clipped.dispose();
// Short cards show fewer normal-aspect tiles; resizing uses cached pixels.
context.IntersectionObserver=undefined;
let resizeNotify,resizeDisconnected=false;
context.ResizeObserver=class {constructor(callback){resizeNotify=callback;}observe(){}unobserve(){}disconnect(){resizeDisconnected=true;}};
const narrow=context.make(),narrowCanvas=new Canvas();narrowCanvas.id='narrow';nodes.set('narrow',narrowCanvas);
let narrowWidth=40;
narrowCanvas.getBoundingClientRect=()=>({width:narrowWidth,height:24,top:200,bottom:224,left:0,right:narrowWidth});
narrow.submit({...base,id:'narrow'});await until(()=>narrowCanvas.presentations===1);
const firstSurface=narrowCanvas.copies.at(-1).media;
assert.equal(firstSurface.copies.length,1,'A narrow card must not squeeze six tiles into its width');
const dimensions=firstSurface.copies[0].args;
assert(Math.abs(dimensions[6]/dimensions[7]-16/9)<1e-9,'Keep natural video thumbnail aspect');
assert.equal(narrowCanvas.width,40);assert.equal(narrowCanvas.height,24);
const beforeResize=videos.at(-1).seeks.length;
narrowWidth=160;resizeNotify([{target:narrowCanvas}]);await until(()=>narrowCanvas.presentations===2);
assert.equal(narrowCanvas.copies.at(-1).media.copies.length,4);
assert.equal(videos.at(-1).seeks.length,beforeResize,'Resize must reuse cached source pixels');
narrow.dispose();assert(resizeDisconnected);
assert.match(script,/touch\(rawCache,rawKey,frames,24\)/);
assert.match(script,/touch\(colorCache,key,strip,64\)/);
const rust=read('src/app/features/editor/timeline_thumbnails.rs');
assert.match(rust,/adjustment_config\(clip_filter\)[\s\S]*adjustment_config\(track_filter\)/);
assert.match(readEditorTrackSources(),/span:clip.source_duration_ticks\(\)/,'Speed-aware source span, not timeline duration');
const trackSources=readEditorTrackSources();
assert.match(trackSources,/transition_interval::clip_visual_bounds/,'Collapse held time consistently inside the adjoining clip layout');
assert.match(trackSources,/time_map\.percent\(cut\.at_ticks\)/,'Applied and empty cut markers must share the same collapsed position');
assert.match(trackSources,/time_map\.display_duration\(\)/,'Clip percentages must exclude held transition time');
assert(!trackSources.includes('class:"timeline-transition-interval"'),'Do not render an extra transition spacer or card');
console.log('PASS: clip-specific frames, ordered LUT/spatial filters, source/filtered caches, single decoder, stale-work rejection, retained pixels, fallback and teardown. Hardware codec QA remains manual.');
