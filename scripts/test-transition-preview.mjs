import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/editor-transitions.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
function fixture({deferredSeeks=false}={}){
  const frames=new Map(),messages=[],videos=[],effects=[];let next=0,resolve,disposed=0;
  const ctx=()=>({globalAlpha:1,draws:[],compositions:0,fillRect(){this.compositions++;this.draws=[];},drawImage(image,...args){this.draws.push({image,args,alpha:this.globalAlpha});}});
  const makeCanvas=()=>({width:0,height:0,isConnected:true,style:{},context:ctx(),getContext(){return this.context;}});
  const canvas=makeCanvas(),status={style:{}},root={dataset:{effectTime:'0',effectPlaying:'false'},closest:()=>null};
  const content={presented:false,toggleAttribute(_,value){this.presented=value;},getBoundingClientRect:()=>({width:160,height:90})};
  const document={hidden:false,getElementById:id=>({'editor-preview-transition':canvas,'editor-transition-status':status,'editor-video-preview':root,'editor-preview-content':content}[id]),
    createElement:tag=>{if(tag==='canvas')return makeCanvas();
      const listeners=new Map();
      const video={dataset:{},readyState:2,videoWidth:160,videoHeight:90,_time:0,seekWrites:[],paused:true,seeking:false,load(){},pause(){this.paused=true;},play(){this.paused=false;return Promise.resolve();},removeAttribute(name){delete this[name];},addEventListener(name,fn){listeners.set(name,fn);},
        get currentTime(){return this._time;},set currentTime(value){this._time=value;this.seekWrites.push(value);if(deferredSeeks){this.seeking=true;this.readyState=1;}},
        settle(){this.seeking=false;this.readyState=2;listeners.get('seeked')?.();}};
      if(tag==='img'){video.complete=true;video.naturalWidth=160;video.naturalHeight=90;video.videoWidth=0;video.videoHeight=0;}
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
for(const [fromKind,toKind] of [['image','image'],['image','video'],['video','image']]) {
  const f=fixture();await f.send({fps:10,cuts:[{id:'mixed',kind:'fade',at:1,before:.2,after:.2,
    from:{...from,kind:fromKind},to:{...to,kind:toKind}}]});
  f.root.dataset.effectTime='1';f.frame();
  assert.equal(f.canvas.style.display,'block','Imported images and mixed cuts must actually composite');
  for(let index=0;index<2;index++)if([fromKind,toKind][index]==='image')assert.deepEqual(f.videos[index].seekWrites,[],'Still images never enter the video seek/decoder path');
  assert.equal(f.messages.length,0);await f.send({stop:true});await f.task;
}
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
  f.videos[0].readyState=1;f.frame();assert.equal(f.status.style.display,'none','A slow helper must not cover continuous video with a blocking loader');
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
  f.videos[0].readyState=1;f.root.dataset.effectTime='1.85';const rendered=f.effects.length;f.frame();
  assert.equal(f.status.style.display,'none','A cached endpoint should not trigger a loading overlay');
  assert.equal(f.canvas.style.display,'block');assert.equal(f.effects.length,rendered+1,'The effect must keep animating from cached valid frames during buffering');
  f.videos[0].readyState=2;f.frame();assert(f.content.presented);
  await f.send({stop:true});await f.task;
  assert.equal(f.disposed,1);assert(!f.content.presented);
}
console.log('PASS: stationary transition caching, held endpoint reuse, filter/resize/decode invalidation and buffering recovery.');

{
  const f=fixture();
  await f.send({fps:30,cuts:[{id:'remove',kind:'fade',at:1,before:.4,after:.4,from,to}]});
  f.root.dataset.effectTime='1';f.frame();assert(f.content.presented);
  await f.send({fps:30,cuts:[]});
  assert.equal(f.canvas.style.display,'none','Choosing None clears the old effect immediately, before another RAF');
  assert(!f.content.presented);assert.equal(f.status.style.display,'none');
  const compositions=f.canvas.context.compositions;
  for(const time of ['0.9','1','1.2','1.8']) {f.root.dataset.effectTime=time;f.frame();}
  assert.equal(f.canvas.context.compositions,compositions,'A None cut must never invoke the compositor');
  assert.equal(f.canvas.style.display,'none');assert.equal(f.videos.length,2,'None must not create any new transition decoders');
  await f.send({stop:true});await f.task;
}
console.log('PASS: selecting None immediately removes stale effects and plain cuts never composite a transition.');

{
  const f=fixture();
  const movingFrom={...from,start:0,duration:4,source_start:0,source_duration:4};
  const movingTo={...to,start:4,duration:4,source_start:10,source_duration:4};
  await f.send({fps:30,cuts:[{id:'continuous',kind:'swipe_left',inserted:false,at:4,before:.4,after:.4,from:movingFrom,to:movingTo}]});
  let previous=3.6;
  for(const time of [3.65,3.8,3.95,4.05,4.2,4.35]) {
    for(const video of f.videos)if(!video.paused)video.currentTime+=(time-previous)*(video.playbackRate||1);
    f.root.dataset.effectTime=String(time);f.root.dataset.effectPlaying='true';f.frame();
    assert.equal(f.canvas.style.display,'block');
    const active=f.videos[time<4?0:1];
    assert(!active.paused,'At least the current clip must keep playing throughout the effect');
    assert(Math.abs(active.currentTime-(time<4?time:10+time-4))<.081,'Source motion follows the unchanged timeline, not a held endpoint');
    previous=time;
  }
  assert(f.effects.length>=6,'Moving decoded frames invalidate the composite cache');
  f.root.dataset.effectTime='4.4';f.frame();assert.equal(f.canvas.style.display,'none','The effect finishes within existing video time');
  await f.send({stop:true});await f.task;
}
console.log('PASS: duration-preserving transition plays the active source on both sides of the cut, with no extra held interval.');

{
  const f=fixture({deferredSeeks:true});
  const movingFrom={...from,start:0,duration:4,source_start:0,source_duration:4};
  const movingTo={...to,start:4,duration:4,source_start:10,source_duration:4};
  await f.send({fps:30,cuts:[{id:'slow-live',kind:'swipe_left',inserted:false,at:4,before:.4,after:.4,from:movingFrom,to:movingTo}]});
  f.root.dataset.effectPlaying='true';
  for(const time of [1.61,1.8,2.0,2.2,2.8,3.0,3.4]) {f.root.dataset.effectTime=String(time);f.frame();}
  assert.deepEqual(f.videos.map(video=>video.seekWrites.length),[1,1],
    'Preloading must seek to stable trim edges once, not chase every advancing playhead position');
  f.videos.forEach(video=>video.settle());
  let clockReads=0;
  const slot=(clip,current)=>({dataset:{clipId:clip.id},readyState:4,seeking:false,videoWidth:160,videoHeight:90,currentTime:current,
    getAttribute:name=>name==='src'?clip.src:null,getVideoPlaybackQuality(){clockReads++;return {totalVideoFrames:clockReads};},
    pause(){throw new Error('Transition renderer must never pause borrowed editor slots');},
    play(){throw new Error('Transition renderer must never play borrowed editor slots');}});
  const outgoing=slot(movingFrom,3.5),incoming=slot(movingTo,10);
  f.document.querySelectorAll=()=>[outgoing,incoming];
  const beforeCounts=f.videos.map(video=>video.seekWrites.length);
  for(const time of [3.65,3.8,3.95,4.05,4.2,4.35]) {
    outgoing.currentTime=Math.min(time,3.99);incoming.currentTime=10+Math.max(0,time-4);
    f.root.dataset.effectTime=String(time);f.frame();
    assert.equal(f.canvas.style.display,'block','A ready live slot must display the actual transition despite delayed helper seeking');
    assert.equal(f.status.style.display,'none');
  }
  assert(clockReads>0,'Real editor slot frames must be used as compositor inputs');
  assert.equal(f.effects.length,6,'Each advancing effect frame must actually be composed');
  assert(f.effects.at(-1).b.context.compositions>=3,'Live incoming decoded frames must update, not stay on a cached still');
  assert.deepEqual(f.videos.map(video=>video.seekWrites.length),beforeCounts,'Borrowing live slots must not disturb stable helper positions');
  await f.send({stop:true});await f.task;
  assert.equal(outgoing.currentTime,3.99);assert.equal(incoming.currentTime,10.35,'Teardown must not seek borrowed editor media');
}

{
  const f=fixture({deferredSeeks:true});
  await f.send({fps:30,cuts:[{id:'cold-seek',kind:'gauss',inserted:false,at:1,before:.4,after:.4,from,to}]});
  f.root.dataset.effectTime='0.7';f.root.dataset.effectPlaying='true';f.frame();
  for(const time of ['0.75','0.85','0.95','1.05']) {f.root.dataset.effectTime=time;f.frame();}
  assert.deepEqual(f.videos.map(video=>video.seekWrites.length),[1,1],'Pending decoder seeks must not be resubmitted');
  f.videos.forEach(video=>video.settle());f.root.dataset.effectTime='1.1';f.frame();
  assert.equal(f.canvas.style.display,'block','A completed slow seek must be allowed to draw before another moving correction');
  assert.equal(f.effects.length,1,'Recovery must render an effect, not only hide the status');
  assert.equal(f.status.style.display,'none');
  await f.send({stop:true});await f.task;
}
console.log('PASS: delayed seeks settle once, real editor slots keep motion, cached frames survive buffering, and recovered transitions actually render.');
