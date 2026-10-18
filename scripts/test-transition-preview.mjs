import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/editor-transitions.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
function fixture(){
  const frames=new Map(),messages=[],videos=[],effects=[];let next=0,resolve,disposed=0;
  const ctx=()=>({globalAlpha:1,draws:[],compositions:0,fillRect(){this.compositions++;this.draws=[];},drawImage(image,...args){this.draws.push({image,args,alpha:this.globalAlpha});}});
  const makeCanvas=()=>({width:0,height:0,isConnected:true,style:{},context:ctx(),getContext(){return this.context;}});
  const canvas=makeCanvas(),status={style:{}},root={dataset:{effectTime:'0',effectPlaying:'false'},closest:()=>null};
  const content={presented:false,toggleAttribute(_,value){this.presented=value;},getBoundingClientRect:()=>({width:160,height:90})};
  const document={hidden:false,getElementById:id=>({'editor-preview-transition':canvas,'editor-transition-status':status,'editor-video-preview':root,'editor-preview-content':content}[id]),
    createElement:tag=>{if(tag==='canvas')return makeCanvas();
      const video={dataset:{},readyState:2,videoWidth:160,videoHeight:90,currentTime:0,paused:true,seeking:false,load(){},pause(){this.paused=true;},play(){this.paused=false;return Promise.resolve();},removeAttribute(name){delete this[name];},addEventListener(){}};
      videos.push(video);return video;}};
  const task=new AsyncFunction('document','dioxus','requestAnimationFrame','cancelAnimationFrame','devicePixelRatio','createTransitionRenderer',source)(document,
    {send:value=>messages.push(value),recv:()=>new Promise(r=>{resolve=r;})},cb=>{frames.set(++next,cb);return next;},id=>frames.delete(id),1,
    ()=>({render:(a,b,kind,progress,w,h)=>{effects.push({kind,progress,w,h,a,b});return makeCanvas();},dispose:()=>disposed++}));
  return {canvas,status,root,content,document,videos,messages,effects,task,get disposed(){return disposed;},
    async send(value){resolve(value);await Promise.resolve();await Promise.resolve();},
    frame(){const [id,cb]=frames.entries().next().value;frames.delete(id);cb();}};
}
const visual={scale_milli:1000,position_x_milli:0,position_y_milli:0,opacity_milli:1000,crop_left:0,crop_top:0,crop_right:0,crop_bottom:0};
const from={id:'a',src:'a.mp4',start:0,duration:1,source_start:2,source_duration:2,visual};
const to={id:'b',src:'b.mp4',start:1,duration:1,source_start:4,source_duration:1,visual};
const kinds=['fade','dip_to_black','white_flash','blur','gauss','slide_left','move_right','move_up','move_down','swipe_left','swipe_right','swipe_up','swipe_down','zoom_in','zoom_out','swirl_in','swirl_out'];
for(const kind of kinds){
  const f=fixture();await f.send({fps:10,cuts:[{id:'cut',kind,at:1,before:.2,after:.2,from,to}]});
  f.frame();assert.equal(f.videos.length,2,'Preload a bounded pair, not every recording');assert.equal(f.canvas.style.display,'none');
  f.root.dataset.effectTime='1';f.frame();
  assert.equal(f.canvas.style.display,'block');assert.equal(f.status.style.display,'none');
  assert.equal(f.videos[0].currentTime,3.8,'Outgoing holds its last retained retimed frame');
  assert.equal(f.videos[1].currentTime,4,'Incoming starts at its retained source trim');
  const draws=f.canvas.context.draws;
  if(kind==='fade'){assert.equal(draws[0].alpha,1);assert(Math.abs(draws[1].alpha-.5)<1e-9);}
  if(kind==='dip_to_black'){assert(draws[0].alpha<1e-9,'Dip reaches black at the cut');}
  if(kind==='slide_left'){assert(Math.abs(draws[0].args[0]+80)<1e-9);assert(Math.abs(draws[1].args[0]-80)<1e-9);}
  if(!['fade','dip_to_black','slide_left'].includes(kind)){assert.equal(f.effects[0].kind,kind);assert(Math.abs(f.effects[0].progress-.5)<1e-9);}
  f.videos[0].readyState=1;f.frame();assert.equal(f.status.style.display,'block','Decoder buffering must be visible');
  f.videos[0].readyState=2;f.document.hidden=true;f.frame();assert.equal(f.canvas.style.display,'none');
  f.document.hidden=false;f.root.dataset.effectTime='1.5';f.frame();assert.equal(f.canvas.style.display,'none');
  assert(f.videos.every(video=>video.paused&&!video.src),'Leaving a transition must release its decoder pair');
  await f.send({stop:true});await f.task;
  assert.equal(f.messages.length,0);
  assert.equal(f.disposed,['fade','dip_to_black','slide_left'].includes(kind)?0:1);
}
for(const kind of kinds){
  const f=fixture();const incoming={...to,start:2};
  await f.send({fps:10,cuts:[{id:'inserted',kind,inserted:true,at:1,before:0,after:1,from,to:incoming}]});
  f.root.dataset.effectPlaying='true';
  f.frame();
  const held=f.videos.map(video=>video.currentTime);
  for(const time of [1,1.25,1.5,1.75,1.99]){
    f.root.dataset.effectTime=String(time);f.frame();
    assert.equal(f.canvas.style.display,'block');
    assert.deepEqual(f.videos.map(video=>video.currentTime),held,'Endpoints must not advance during the inserted interval');
    assert(f.videos.every(video=>video.paused),'Neither clip plays during the inserted transition');
  }
  f.root.dataset.effectTime='2';f.frame();assert.equal(f.canvas.style.display,'block','Hold the completed frame while the incoming slot is not ready');
  f.document.querySelector=()=>({dataset:{clipId:'b'}});f.frame();assert.equal(f.canvas.style.display,'none','Release only after incoming handoff');
  await f.send({stop:true});await f.task;
}
console.log('PASS: all transition draw modes, legacy overlap and inserted held-frame timing, bounded preloading, loading state, hidden workspace and teardown. Actual desktop pixels remain manual QA.');

// Exercise the real preview's endpoint composition, not just shader selection.
// Even two equal source images must retain distinct framing across the wipe.
{
  const f=fixture();
  const outgoing={...from,zoom:{scale:2,focus_x:.25,focus_y:.75}};
  const incoming={...to,start:2,zoom:{scale:1,focus_x:.5,focus_y:.5}};
  await f.send({fps:10,cuts:[{id:'swipe-framing',kind:'swipe_down',inserted:true,at:1,before:0,after:1,from:outgoing,to:incoming}]});
  f.root.dataset.effectPlaying='true';
  for(const time of [1,1.25,1.5,1.75,1.99]) {
    f.root.dataset.effectTime=String(time);f.frame();
    const effect=f.effects.at(-1);
    assert.equal(effect.kind,'swipe_down');
    assert(Math.abs(effect.progress-(time-1))<1e-9);
    assert.deepEqual(effect.a.context.draws[0].args.slice(4),[-40,-67.5,320,180],
      'Outgoing frame must keep its 2x zoom and off-center focus for the entire effect');
    assert.deepEqual(effect.b.context.draws[0].args.slice(4),[0,0,160,90],
      'Incoming frame must keep its independent unzoomed framing');
    assert.equal(f.canvas.style.transform,'none','Do not apply the live zoom again');
    assert(f.content.presented,'A completed transition must take presentation ownership over the freeze fallback');
  }
  await f.send({stop:true});await f.task;
  assert(!f.content.presented,'Cleanup must restore normal fallback presentation');
  assert.equal(f.canvas.style.display,'none');
}
console.log('PASS: Swipe composites independently framed held endpoints, avoids double zoom, and releases presentation ownership.');

{
  const f=fixture();
  await f.send({fps:30,cuts:[{id:'cached',kind:'gauss',inserted:true,at:1,before:0,after:1,from,to:{...to,start:2}}]});
  f.root.dataset.effectTime='1.5';
  for(let i=0;i<30;i++)f.frame();
  assert.equal(f.effects.length,1,'An unchanged paused transition must not upload and composite every RAF');
  const endpoint=f.effects[0].a;
  assert.equal(endpoint.context.compositions,1);
  f.root.dataset.effectTime='1.75';f.frame();
  assert.equal(f.effects.length,2,'Changed progress must render immediately');
  assert.equal(endpoint.context.compositions,1,'Held endpoint images are reused as progress changes');
  const lookup=f.document.getElementById;
  const filters={version:1,config:{enabled:false}};
  f.document.getElementById=id=>id==='editor-preview-adjusted-frame'?{keliosAdjustments:filters}:lookup(id);
  f.frame();assert.equal(endpoint.context.compositions,2,'Filter configuration changes invalidate endpoint images');
  f.content.getBoundingClientRect=()=>({width:320,height:180});
  f.frame();assert.equal(f.canvas.width,320);assert.equal(endpoint.context.compositions,3,'Resize invalidates endpoint images');
  f.videos[0].keliosFrameVersion++;f.frame();
  assert.equal(endpoint.context.compositions,4,'A newly decoded frame invalidates the cached endpoint');
  f.videos[0].readyState=1;f.frame();assert.equal(f.status.style.display,'block','Caching cannot hide buffering');
  f.videos[0].readyState=2;f.frame();assert(f.content.presented);
  await f.send({stop:true});await f.task;
  assert.equal(f.disposed,1);assert(!f.content.presented);
}
console.log('PASS: stationary transition caching, held endpoint reuse, filter/resize/decode invalidation and buffering recovery.');
