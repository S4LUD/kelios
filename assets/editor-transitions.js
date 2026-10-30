// Duration-preserving transitions use live editor slots when available. Owned
// helper decoders prewarm stable trim edges, never chase the playing transport.
const canvas=document.getElementById('editor-preview-transition');
const status=document.getElementById('editor-transition-status');
const context=canvas?.getContext('2d',{alpha:false});
let config={cuts:[],fps:30},pair=null,frame=0,stopped=false,reported=false,renderer=null;
const previewContent=document.getElementById('editor-preview-content');
let bounds=null;
const resizeObserver=typeof ResizeObserver==='function'?new ResizeObserver(()=>{bounds=null;}):null;
if(previewContent)resizeObserver?.observe(previewContent);
const release=()=>{if(pair){for(const media of pair.media){media.pause?.();media.removeAttribute('src');media.load?.();}pair=null;}};
const visible=(show,loading=false)=>{if(canvas)canvas.style.display=show?'block':'none';document.getElementById('editor-preview-content')?.toggleAttribute('data-transition-presented',show);if(status)status.style.display=loading?'block':'none';};
const create=clip=>{const image=clip.kind==='image';const media=document.createElement(image?'img':'video');media.muted=true;media.playsInline=true;media.preload='auto';media.crossOrigin='anonymous';media.dataset.clipId=clip.id;
  media.keliosFrameVersion=0;
  for(const event of ['load','loadeddata','seeked'])media.addEventListener(event,()=>{media.keliosFrameVersion++;});
  media.addEventListener('error',()=>{if(!stopped&&pair?.media.includes(media)&&!reported){reported=true;dioxus.send('Unable to decode a transition clip. Check that its source is available.');}});
  media.src=clip.src;media.load?.();return media;};
const align=(media,clip,time,playing)=>{
  if(clip.kind==='image')return media.complete&&media.naturalWidth>0&&media.naturalHeight>0;
  const rate=clip.source_duration/clip.duration;
  const local=Math.max(0,Math.min(clip.duration-1/config.fps,time-clip.start));
  const target=clip.source_start+local*rate;
  if(media.readyState<1)return false;
  let settled=false;
  if(media.keliosSeekTarget!==undefined){
    if(media.seeking||media.readyState<2)return false;
    delete media.keliosSeekTarget;settled=true;
  }
  // A decoded frame must be allowed to draw before another playing correction.
  // Otherwise slow seeks keep advancing the target and never present a frame.
  if(!media.seeking && !(playing&&settled) && Math.abs(media.currentTime-target)>(playing?Math.max(.25,2/config.fps):.001)){
    media.keliosSeekTarget=target;media.currentTime=target;
    if(!media.seeking&&media.readyState>=2)delete media.keliosSeekTarget;
  }
  const moving=playing&&time>=clip.start&&time<clip.start+clip.duration-1/config.fps;
  if(moving){media.playbackRate=Math.max(.0625,Math.min(16,rate));if(media.paused)media.play().catch(()=>{});}else media.pause();
  return media.readyState>=2&&!media.seeking;
};
const liveSource=(clip,time)=>{
  if(time>=clip.start+clip.duration)return null; // Do not expose frames past a retained trim.
  const rate=clip.source_duration/clip.duration;
  const target=clip.source_start+Math.max(0,Math.min(clip.duration-1/config.fps,time-clip.start))*rate;
  for(const media of document.querySelectorAll?.('video.editor-preview-media[data-clip-id]')||[]){
    if(media.dataset.clipId===clip.id && media.getAttribute('src')===clip.src
      && media.readyState>=2&&!media.seeking&&media.videoWidth>0&&media.videoHeight>0
      && media.currentTime>=clip.source_start-.001
      && Math.abs(media.currentTime-target)<=Math.max(.15*rate,2*rate/config.fps))return media;
  }
  return null;
};
const sourceFor=(index,clip,cut,time,playing,active)=>{
  const held=cut.inserted?(index===0?cut.at:clip.start):(index===0?clip.start+clip.duration:clip.start);
  const live=!cut.inserted?liveSource(clip,active?time:held):null;
  const helper=pair.media[index];
  // Warm fixed endpoints before the effect. If the primary slot supplies the
  // moving image, only keep the helper ready for the other side of the cut.
  const target=!cut.inserted&&active&&!live?time:held;
  const ready=align(helper,clip,target,playing&&active&&!cut.inserted&&!live);
  return live?{media:live,ready:true}:{media:helper,ready};
};
const drawClip=(media,clip,target,zoom)=>{
  const w=target.width,h=target.height,ctx=target.getContext('2d',{alpha:false});
  ctx.globalAlpha=1;ctx.fillStyle='black';ctx.fillRect(0,0,w,h);
  const filtered=document.getElementById('editor-preview-adjusted-frame')?.keliosAdjustments;
  const source=filtered?.config.enabled&&(filtered.config.track_enabled||filtered.config.clip_filters?.[clip.id]?.enabled)?filtered.drawMedia(media):media;
  const base=pair.base;const bctx=base.getContext('2d',{alpha:false});
  bctx.fillStyle='black';bctx.fillRect(0,0,w,h);
  const sourceWidth=media.videoWidth||media.naturalWidth,sourceHeight=media.videoHeight||media.naturalHeight;
  const scale=Math.min(w/sourceWidth,h/sourceHeight);
  const sw=sourceWidth*scale,sh=sourceHeight*scale;
  bctx.drawImage(source,(w-sw)/2,(h-sh)/2,sw,sh);
  const visual=clip.visual,s=visual.scale_milli/1000*(zoom?.scale??1);
  const originX=w*(zoom?.focus_x??.5),originY=h*(zoom?.focus_y??.5);
  const x=w*visual.crop_left/10000,y=h*visual.crop_top/10000;
  const cw=w*(10000-visual.crop_left-visual.crop_right)/10000,ch=h*(10000-visual.crop_top-visual.crop_bottom)/10000;
  ctx.globalAlpha=visual.opacity_milli/1000;
  ctx.drawImage(base,x,y,cw,ch,originX*(1-s)+w*visual.position_x_milli/1000+x*s,originY*(1-s)+h*visual.position_y_milli/1000+y*s,cw*s,ch*s);
  ctx.globalAlpha=1;
};
const render=()=>{
  if(stopped)return;
  frame=requestAnimationFrame(render);
  if(!canvas?.isConnected||!config.cuts.length){visible(false);release();return;}
  const root=document.getElementById('editor-video-preview'),content=document.getElementById('editor-preview-content');
  if(document.hidden||root?.closest?.('[inert]')){visible(false);if(pair)for(const media of pair.media)media.pause?.();return;}
  const time=Number(root?.dataset.effectTime||0),playing=root?.dataset.effectPlaying==='true'&&!root?.dataset.timelineHold;
  // Keep the finished incoming frame on top until the primary video slot has
  // painted its handoff. Never expose the outgoing frame between the two.
  const activeId=document.querySelector?.('[data-editor-video-active="true"]')?.dataset.clipId;
  const handoff=config.cuts.find(cut=>cut.inserted&&time>=cut.at+cut.after&&time<cut.at+cut.after+.5&&activeId!==cut.to.id);
  const cut=handoff||config.cuts.find(cut=>time>=cut.at-cut.before-2&&time<cut.at+cut.after);
  if(!cut){visible(false);release();return;}
  if(pair?.id!==cut.id){release();pair={id:cut.id,media:[create(cut.from),create(cut.to)],base:document.createElement('canvas'),from:document.createElement('canvas'),to:document.createElement('canvas')};}
  const active=!!handoff||(time>=cut.at-cut.before&&time<cut.at+cut.after);
  try{
    const a=sourceFor(0,cut.from,cut,time,playing,active),b=sourceFor(1,cut.to,cut,time,playing,active);
    if(!context||!content){visible(false);return;}
    const rect=bounds??content.getBoundingClientRect();
    if(resizeObserver)bounds=rect;
    if(!rect.width||!rect.height){visible(false);return;}
    const ratio=Math.min(devicePixelRatio||1,2,1920/rect.width,1080/rect.height);
    const w=Math.max(2,Math.round(rect.width*ratio)),h=Math.max(2,Math.round(rect.height*ratio));
    for(const target of [canvas,pair.base,pair.from,pair.to]){if(target.width!==w||target.height!==h){target.width=w;target.height=h;pair.keys=null;pair.drawKey=null;}}
    // Inserted endpoints already include their own frozen framing. Applying the
    // live interval zoom to the result would reset or double-zoom both images.
    canvas.style.transform=cut.inserted?'none':'scale(var(--transition-zoom,1))';
    const progress=Math.max(0,Math.min(1,(time-(cut.at-cut.before))/(cut.before+cut.after)));
    // Live slot clocks/decoded frames invalidate composition during playback;
    // fixed helper edges can still be reused when size/filters do not change.
    const filterVersion=document.getElementById('editor-preview-adjusted-frame')?.keliosAdjustments?.version??0;
    const sources=[a.media,b.media];
    const readiness=[a.ready,b.ready];
    const keys=sources.map((media,index)=>readiness[index]?`${media===pair.media[index]?'helper':'slot'}:${w}:${h}:${filterVersion}:${media.currentTime}:${media.keliosFrameVersion}:${media.getVideoPlaybackQuality?.().totalVideoFrames??0}`:(pair.keys?.[index]??null));
    const targets=[pair.from,pair.to],clips=[cut.from,cut.to];
    for(let i=0;i<2;i++)if(readiness[i]&&pair.keys?.[i]!==keys[i])drawClip(sources[i],clips[i],targets[i],cut.inserted?clips[i].zoom:null);
    pair.keys=keys;
    if(!['slide_left','dip_to_black','fade'].includes(cut.kind))renderer ||= createTransitionRenderer();
    if(!active){visible(false);return;}
    if(keys.some(key=>key===null)){visible(false,!!cut.inserted);return;}
    const drawKey=`${keys.join('|')}:${progress}`;
    if(pair.drawKey===drawKey){visible(true);return;}
    context.globalAlpha=1;context.fillStyle='black';context.fillRect(0,0,w,h);
    if(cut.kind==='slide_left'){context.drawImage(pair.from,-progress*w,0);context.drawImage(pair.to,(1-progress)*w,0);}
    else if(cut.kind==='dip_to_black'){context.globalAlpha=progress<.5?1-progress*2:progress*2-1;context.drawImage(progress<.5?pair.from:pair.to,0,0);}
    else if(cut.kind==='fade'){context.drawImage(pair.from,0,0);context.globalAlpha=progress;context.drawImage(pair.to,0,0);}
    else {renderer ||= createTransitionRenderer();context.drawImage(renderer.render(pair.from,pair.to,cut.kind,progress,w,h),0,0,w,h);}
    context.globalAlpha=1;pair.drawKey=drawKey;visible(true);reported=false;
  }catch(error){visible(false);if(!reported){dioxus.send(`Transition preview failed: ${error.message}`);reported=true;}}
};
frame=requestAnimationFrame(render);
try{while(true){const message=await dioxus.recv();if(message.stop)break;visible(false);release();config=message;reported=false;}}
finally{stopped=true;cancelAnimationFrame(frame);resizeObserver?.disconnect();release();renderer?.dispose();visible(false);}
