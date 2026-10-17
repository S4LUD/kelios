// One serial background decoder per editor, shared by every clip. No preview
// media, project assets, disk files or playback clocks are mutated here.
function createTimelineThumbnails() {
  const requests=new Map(), rawCache=new Map(), colorCache=new Map();
  let running=false, disposed=false, timer=0, active=null;
  const video=document.createElement('video');
  video.muted=true;video.playsInline=true;video.preload='auto';video.crossOrigin='anonymous';
  let videoSource='';
  const touch=(cache,key,value,limit)=>{
    cache.delete(key);cache.set(key,value);
    while(cache.size>limit)cache.delete(cache.keys().next().value);
    return value;
  };
  const get=(cache,key)=>cache.has(key)?touch(cache,key,cache.get(key),cache===rawCache?24:64):null;
  const current=job=>!disposed&&requests.get(job.config.id)===job;
  const visible=job=>{
    if(observer&&!job.intersecting)return false;
    const node=document.getElementById(job.config.id);
    if(!node)return false;
    const rect=node.getBoundingClientRect();
    return rect.width>0&&rect.height>0&&rect.bottom>0&&rect.top<innerHeight&&rect.right>0&&rect.left<innerWidth;
  };
  function wait(target,event,ready,signal,action) {
    return new Promise((resolve,reject)=>{
      let timeout;
      const clean=()=>{clearTimeout(timeout);target.removeEventListener(event,changed);target.removeEventListener('error',failed);signal.removeEventListener('abort',aborted);};
      const changed=()=>{if(ready()){clean();resolve();}};
      const failed=()=>{clean();reject(new Error('Thumbnail source could not be decoded'));};
      const aborted=()=>{clean();reject(new Error('Thumbnail request superseded'));};
      target.addEventListener(event,changed);target.addEventListener('error',failed);signal.addEventListener('abort',aborted,{once:true});
      timeout=setTimeout(failed,6000);
      try {if(signal.aborted){aborted();return;}action?.();changed();}catch(error){clean();reject(error);}
    });
  }
  async function imageSource(source,signal) {
    const image=new Image();image.crossOrigin='anonymous';
    try {
      await wait(image,'load',()=>image.complete&&image.naturalWidth>0,signal,()=>{image.src=source;});
      return image;
    } catch(error) {image.removeAttribute('src');throw error;}
  }
  function capture(media) {
    const tile=document.createElement('canvas');tile.width=96;tile.height=54;
    const context=tile.getContext('2d',{willReadFrequently:true});
    const width=media.videoWidth||media.naturalWidth,height=media.videoHeight||media.naturalHeight;
    if(!context||!width||!height)throw new Error('Thumbnail has no decoded pixels');
    const scale=Math.max(96/width,54/height);
    context.drawImage(media,(96-width*scale)/2,(54-height*scale)/2,width*scale,height*scale);
    return context.getImageData(0,0,96,54);
  }
  async function decode(config,signal) {
    if(config.image){const image=await imageSource(config.source,signal);return [capture(image)];}
    if(videoSource!==config.source||video.error) {
      videoSource=config.source;
      await wait(video,'loadeddata',()=>video.readyState>=2,signal,()=>{video.src=config.source;video.load();});
    }
    const frames=[];
    for(const requested of config.times) {
      if(signal.aborted)throw new Error('Thumbnail request superseded');
      // Stay inside the media duration even for a rounded final source tick.
      const time=Math.max(0,Math.min(requested,Number.isFinite(video.duration)?Math.max(0,video.duration-.001):requested));
      await wait(video,'seeked',()=>video.readyState>=2&&!video.seeking&&Math.abs(video.currentTime-time)<.002,signal,()=>{
        if(Math.abs(video.currentTime-time)>=.002||video.readyState<2)video.currentTime=time;
      });
      frames.push(capture(video));
    }
    return frames;
  }
  function present(job,strip) {
    if(!current(job))return;
    const canvas=document.getElementById(job.config.id),context=canvas?.getContext('2d');
    if(!context)return;
    // Keep thumbnail tiles at their natural aspect ratio. A short clip shows
    // fewer tiles instead of squeezing all six source samples into its width.
    const rect=canvas.getBoundingClientRect(),ratio=Math.min(globalThis.devicePixelRatio||1,2);
    const width=Math.max(1,Math.min(8192,Math.round(rect.width*ratio)));
    const height=Math.max(1,Math.min(512,Math.round(rect.height*ratio)));
    const surface=document.createElement('canvas');surface.width=width;surface.height=height;
    const target=surface.getContext('2d');if(!target)return;
    const tile=height*96/54;
    for(let x=0;x<width;x+=tile){
      const index=Math.min(5,Math.floor(x/width*6));
      target.drawImage(strip,index*96,0,96,54,x,0,tile,height);
    }
    if(!current(job))return;
    canvas.width=width;canvas.height=height;
    context.drawImage(surface,0,0);canvas.style.visibility='visible';
    job.size=`${rect.width}:${rect.height}`;
  }
  async function render(job) {
    const config=job.config,key=JSON.stringify([config.source,config.image,config.times,config.stages]);
    const cached=get(colorCache,key);if(cached){present(job,cached);return;}
    const rawKey=JSON.stringify([config.source,config.image,config.times]);
    let frames=get(rawCache,rawKey);
    if(!frames) {
      try {frames=await decode(config,job.controller.signal);}
      catch(error) {
        videoSource='';
        if(!current(job)||job.controller.signal.aborted)throw error;
        // Unsupported codecs keep the asset thumbnail, with its filters applied.
        if(!config.fallback)throw error;
        frames=[capture(await imageSource(config.fallback,job.controller.signal))];
        // A fallback is not the requested source range: do not cache it as one.
      }
      if(frames.length===6||config.image)touch(rawCache,rawKey,frames,24);
    }
    if(!current(job))return;
    const strip=document.createElement('canvas');strip.width=576;strip.height=54;
    const context=strip.getContext('2d');if(!context)return;
    for(let i=0;i<6;i++) {
      const frame=frames[i%frames.length];
      const filtered=thumbnailColors(frame.data,96,54,config.stages);
      context.putImageData(new ImageData(filtered,96,54),i*96,0);
    }
    if(!current(job))return;
    if(frames.length===6||config.image)touch(colorCache,key,strip,64);
    present(job,strip);
  }
  const observer=typeof IntersectionObserver==='function'?new IntersectionObserver(entries=>{
    for(const entry of entries){const job=requests.get(entry.target.id);if(job)job.intersecting=entry.isIntersecting;}
    schedule();
  }):null;
  const resize=typeof ResizeObserver==='function'?new ResizeObserver(entries=>{
    for(const entry of entries){const job=requests.get(entry.target.id);if(!job)continue;
      const rect=entry.target.getBoundingClientRect();
      if(job.size!==`${rect.width}:${rect.height}`){job.started=false;schedule();}
    }
  }):null;
  async function pump() {
    timer=0;if(running||disposed)return;running=true;
    try {
      while(!disposed) {
        const job=[...requests.values()].find(job=>!job.started&&visible(job));
        if(!job)break;
        job.started=true;active=job;
        try {await render(job);}catch{/* Leave the previous completed strip/fallback visible. */}
        active=null;
        // Yield between clips so scrolling and editing never wait for the queue.
        await new Promise(resolve=>setTimeout(resolve,0));
      }
    } finally {running=false;}
  }
  function schedule(){if(!disposed&&!timer)timer=setTimeout(pump,80);}
  return {
    refs:0,
    submit(config,client) {
      const previous=requests.get(config.id);previous?.controller.abort();
      const job={config,client,controller:new AbortController(),started:false,intersecting:previous?.intersecting||false};requests.set(config.id,job);
      const canvas=document.getElementById(config.id);if(canvas){observer?.observe(canvas);resize?.observe(canvas);}
      schedule();
    },
    remove(id,client) {
      const job=requests.get(id);if(!job||job.client!==client)return;
      job.controller.abort();requests.delete(id);
      const canvas=document.getElementById(id);if(canvas){observer?.unobserve(canvas);resize?.unobserve(canvas);}
    },
    dispose() {
      disposed=true;clearTimeout(timer);active?.controller.abort();
      for(const job of requests.values())job.controller.abort();
      requests.clear();rawCache.clear();colorCache.clear();observer?.disconnect();resize?.disconnect();
      video.pause();video.removeAttribute('src');video.load();
    }
  };
}
const runtime=window.__keliosTimelineThumbnails ||= createTimelineThumbnails();
runtime.refs++;
const client=Symbol('timeline filmstrip');
let owner=null;
try {
  while(true) {
    const config=await dioxus.recv();if(config.stop)break;
    if(owner&&owner!==config.id)runtime.remove(owner,client);
    owner=config.id;runtime.submit(config,client);
  }
} finally {
  if(owner)runtime.remove(owner,client);
  if(--runtime.refs===0){runtime.dispose();if(window.__keliosTimelineThumbnails===runtime)delete window.__keliosTimelineThumbnails;}
}
