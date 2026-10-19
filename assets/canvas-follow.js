// Reads a saved source-clock plan. No mouse listeners, capture, decoder, timers,
// or RAF: the existing preview clock calls this synchronously at its live time.
const root=document.getElementById('editor-video-preview');
let config={},stopped=false,wasFollowing=false;
const upper=(array,time,key)=>{let low=0,high=array.length;while(low<high){const mid=(low+high)>>>1;if((key?array[mid][key]:array[mid])<=time)low=mid+1;else high=mid;}return low;};
const clamp=value=>Math.max(0,Math.min(1,value));
function clipPosition(clip,ticks) {
  const plan=config.plan;if(!clip||clip.asset!==plan?.source_asset_id)return null;
  const offset=Math.max(0,Math.min(clip.duration,ticks-clip.start));
  const source=clip.source_start+Math.floor(offset*(clip.source_duration/clip.duration));
  const points=plan.points;if(!points?.length)return null;
  const index=upper(points,source,'at_ticks');
  const a=points[Math.max(0,index-1)],b=points[index]||a;
  const p=b.at_ticks>a.at_ticks?clamp((source-a.at_ticks)/(b.at_ticks-a.at_ticks)):0;
  const continuous=plan.version>=2&&plan.version<=7;
  const elapsed=Math.max(0,source-a.at_ticks),tau=plan.smoothing_ticks;
  const remaining=continuous?Math.exp(-elapsed/tau):0;
  const ramps=plan.caret_ramp_starts||[],rampIndex=upper(ramps,a.at_ticks);
  const ramp=plan.version>=6&&b.at_ticks>a.at_ticks&&rampIndex>0&&ramps[rampIndex-1]===a.at_ticks;
  const aspect=plan.settings.source_aspect_milli/1000;
  const extents=[Math.min(1,config.view_aspect/aspect),Math.min(1,aspect/config.view_aspect)];
  return ['x','y'].map((key,i)=>{
    if(extents[i]>=1)return .5;
    const velocity=ramp?(b.target[i]-a.target[i])/(b.at_ticks-a.at_ticks):0;
    const center=(ramp?Math.round(a.target[i]+velocity*(elapsed-tau)+(a[key]-a.target[i]+velocity*tau)*remaining)
      :continuous?Math.round(a.target[i]+(a[key]-a.target[i])*remaining):a[key]+(b[key]-a[key])*p)/10000;
    const framed=.5+(center-.5)*clip.scale/1000+clip[key]/1000;
    return clamp((framed-extents[i]/2)/(1-extents[i]));
  });
}
function position(ticks,manual) {
  const clips=config.clips||[],index=Math.max(0,upper(clips,ticks,'start')-1);
  for(const i of [Math.max(0,index-1),index]) {
    const a=clips[i],b=clips[i+1];if(!a||!b||a.start+a.duration!==b.start||!a.before&&!a.after)continue;
    const start=b.start-a.before,end=b.start+a.after;
    if(ticks>=start&&ticks<end) {
      const from=clipPosition(a,ticks),to=clipPosition(b,ticks);
      if(!from&&!to)return manual;
      const x=from||manual,y=to||manual,p=clamp((ticks-start)/(end-start)),e=p*p*(3-2*p);
      return [x[0]+(y[0]-x[0])*e,x[1]+(y[1]-x[1])*e];
    }
  }
  const clip=clips[index];
  return clip&&ticks>=clip.start&&ticks<clip.start+clip.duration?clipPosition(clip,ticks)||manual:manual;
}
function render(seconds) {
  if(stopped||!root?.isConnected)return;
  if(config.owner!==root.dataset.projectOwner)return;
  if(!config.enabled&&!wasFollowing)return;
  const canvas=document.getElementById('editor-preview-canvas'),viewport=document.getElementById('editor-preview-viewport'),content=document.getElementById('editor-preview-content');
  if(!canvas||!viewport||!content)return;
  if(canvas.dataset.canvasFit!=='fill'){
    if(wasFollowing){content.style.translate='';content.style.willChange='';wasFollowing=false;}
    return;
  }
  const manual=[Number(canvas.dataset.canvasPositionX||50)/100,Number(canvas.dataset.canvasPositionY||50)/100];
  const following=config.enabled&&config.plan&&Math.abs(Number(canvas.dataset.canvasAspect)-9/16)<.001;
  wasFollowing=!!following;
  const pan=following?position(Math.max(0,Math.round(seconds*config.tps)),manual):manual;
  const w=parseFloat(viewport.style.width),h=parseFloat(viewport.style.height),cw=parseFloat(content.style.width),ch=parseFloat(content.style.height);
  if(![w,h,cw,ch].every(Number.isFinite))return;
  const left=`${(w-cw)*manual[0]}px`,top=`${(h-ch)*manual[1]}px`;
  if(content.style.left!==left)content.style.left=left;
  if(content.style.top!==top)content.style.top=top;
  // Keep layout offsets static; only the compositor pan changes each frame.
  const translate=following?`${(w-cw)*(pan[0]-manual[0])}px ${(h-ch)*(pan[1]-manual[1])}px`:'';
  if(content.style.translate!==translate)content.style.translate=translate;
  const hint=following?'translate':'';
  if(content.style.willChange!==hint)content.style.willChange=hint;
}
if(root)root.keliosFollowAt=render;
try {while(true){const message=await dioxus.recv();if(message.stop)break;config=message;render(Number(root?.dataset.effectTime||0));}}
finally {stopped=true;if(root?.keliosFollowAt===render){delete root.keliosFollowAt;const content=document.getElementById('editor-preview-content');if(content){content.style.translate='';content.style.willChange='';}}config={};}
