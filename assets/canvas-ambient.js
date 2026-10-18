// Reuse the already-decoded main preview/filtered/transition frame. No second
// video element, decoder, audio route or independent playback clock is created.
const ambient=document.getElementById('editor-preview-ambient');
const context=ambient?.getContext('2d',{alpha:false});
const prepared=document.createElement('canvas'),scratch=prepared.getContext('2d',{alpha:false});
const output=document.createElement('canvas'),paint=output.getContext('2d',{alpha:false});
const extended=document.createElement('canvas'),edges=extended.getContext('2d',{alpha:false});
let settings={mode:'color',blur_percent:40,dim_percent:25},frame=0,stopped=false,lastKey='',lastConfig=null,reported=false,draft=false;
function present(show) {
  if(!ambient)return;
  ambient.style.transition=`opacity 180ms ease, visibility 0s linear ${show?0:180}ms`;
  ambient.style.visibility=show?'visible':'hidden';ambient.style.opacity=show?'1':'0';
}
const update=(value,isDraft=false)=>{settings=value;draft=isDraft;lastKey='';if(!['video_fill','blurred_video'].includes(value.mode))present(false);};
if(ambient)ambient.keliosAmbientUpdate=update;
function prepare(source,content,w,h,cw,ch,cover) {
  prepared.width=w;prepared.height=h;
  scratch.imageSmoothingEnabled=true;scratch.imageSmoothingQuality='high';
  scratch.fillStyle='black';scratch.fillRect(0,0,w,h);
  const style=getComputedStyle(source),rect=content.getBoundingClientRect(),ratio=cw/rect.width;
  const matrix=new DOMMatrix(style.transform==='none'?undefined:style.transform);
  const origin=style.transformOrigin.split(' ').map(Number.parseFloat);
  scratch.save();
  // Map original decoded pixels straight into the covered output. Never first
  // rasterize a foreground-sized thumbnail and then enlarge that thumbnail.
  scratch.translate((w-cw*cover)/2,(h-ch*cover)/2);
  scratch.scale(cover,cover);
  scratch.beginPath();scratch.rect(0,0,cw,ch);scratch.clip();
  scratch.translate((origin[0]||0)*ratio,(origin[1]||0)*ratio);
  scratch.transform(matrix.a,matrix.b,matrix.c,matrix.d,matrix.e*ratio,matrix.f*ratio);
  scratch.translate(-(origin[0]||0)*ratio,-(origin[1]||0)*ratio);
  scratch.globalAlpha=Math.max(0,Math.min(1,Number(style.opacity)||0));
  const inset=/^inset\(([^)]+)\)/.exec(style.clipPath);
  if(inset) {
    let sides=inset[1].split(/\s+/).map(value=>Number.parseFloat(value));
    if(sides.length===1)sides=Array(4).fill(sides[0]);
    if(sides.length===2)sides=[sides[0],sides[1],sides[0],sides[1]];
    if(sides.length===3)sides.push(sides[1]);
    if(sides.length===4&&sides.every(Number.isFinite)) {
      const [t,r,b,l]=sides;scratch.beginPath();scratch.rect(cw*l/100,ch*t/100,cw*(1-(l+r)/100),ch*(1-(t+b)/100));scratch.clip();
    }
  }
  const sw=source.videoWidth||source.naturalWidth||source.width,sh=source.videoHeight||source.naturalHeight||source.height;
  const scale=Math.min(cw/sw,ch/sh);
  scratch.drawImage(source,(cw-sw*scale)/2,(ch-sh*scale)/2,sw*scale,sh*scale);
  scratch.restore();
}
function render() {
  if(stopped)return;frame=requestAnimationFrame(render);
  if(!context||!scratch||!paint||!ambient?.isConnected||!['video_fill','blurred_video'].includes(settings.mode)||document.hidden)return;
  const root=document.getElementById('editor-video-preview'),content=document.getElementById('editor-preview-content');
  if(!root||!content||root.hasAttribute('data-replay-pending'))return;
  const frozen=document.getElementById('editor-preview-freeze-frame');
  if(frozen?.classList.contains('visible'))return;
  const transition=document.getElementById('editor-preview-transition');
  const filtered=document.getElementById('editor-preview-adjusted-frame');
  const media=content.querySelector('[data-editor-video-active="true"]')||content.querySelector('img.editor-preview-media');
  let source=transition?.style.display==='block'?transition:
    content.classList.contains('editor-filter-preview-active')&&filtered?.style.display==='block'?filtered:media;
  if(source===media&&content.classList.contains('editor-filter-preview-requested'))return;
  if(!source){context.fillStyle='black';context.fillRect(0,0,ambient.width,ambient.height);present(true);lastKey='';return;}
  if(source.seeking||(source.readyState!==undefined&&source.readyState<2)||source.complete===false)return;
  const bounds=ambient.parentElement.getBoundingClientRect(),box=content.getBoundingClientRect();
  if(!bounds.width||!bounds.height||!box.width||!box.height)return;
  // Match physical display pixels, with a 4K-side allocation safety limit.
  const ratio=Math.min(Math.max(1,globalThis.devicePixelRatio||1),4096/bounds.width,4096/bounds.height);
  const w=Math.max(2,Math.round(bounds.width*ratio)),h=Math.max(2,Math.round(bounds.height*ratio));
  const cw=Math.max(2,Math.round(box.width*ratio)),ch=Math.max(2,Math.round(box.height*ratio));
  const style=getComputedStyle(source);
  const stamp=source===transition?root.dataset.effectTime:source===filtered?
    filtered.keliosAdjustments?.presentationSerial??media?.currentTime:
    media?.getVideoPlaybackQuality?.().totalVideoFrames??media?.currentTime??0;
  const key=[source.id,source.currentSrc||source.src,stamp,w,h,cw,ch,style.transform,style.clipPath,style.opacity].join(':');
  const config=filtered?.keliosAdjustments?.config;
  if(key===lastKey&&config===lastConfig&&ambient.style.visibility==='visible')return;
  try {
    output.width=w;output.height=h;
    const strength=settings.blur_percent/100;
    const sigma=Math.min(w,h)*strength*.012;
    const scale=Math.max(w/cw,h/ch);
    const bleed=Math.ceil(3*sigma);
    prepare(source,content,w,h,cw,ch,scale);
    let blurSource=prepared;
    if(bleed>0) {
      // Extend edge pixels into blur-only padding; never enlarge the picture.
      extended.width=w+2*bleed;extended.height=h+2*bleed;
      edges.imageSmoothingEnabled=false;
      const columns=[[0,1,0,bleed],[0,w,bleed,w],[w-1,1,w+bleed,bleed]];
      const rows=[[0,1,0,bleed],[0,h,bleed,h],[h-1,1,h+bleed,bleed]];
      for(const [sx,sw,dx,dw] of columns)for(const [sy,sh,dy,dh] of rows)
        edges.drawImage(prepared,sx,sy,sw,sh,dx,dy,dw,dh);
      blurSource=extended;
    }
    paint.imageSmoothingEnabled=true;paint.imageSmoothingQuality='high';
    paint.fillStyle='black';paint.fillRect(0,0,w,h);
    // Framing is fixed; only the blur kernel and its edge padding change.
    paint.filter=sigma>0?`blur(${sigma}px)`:'none';
    paint.drawImage(blurSource,-bleed,-bleed);
    paint.filter='none';
    if(strength>0) {
      const sheen=paint.createLinearGradient(0,0,0,h);
      sheen.addColorStop(0,`rgba(255,255,255,${strength*.10})`);
      sheen.addColorStop(1,`rgba(255,255,255,${strength*.025})`);
      paint.fillStyle=sheen;paint.fillRect(0,0,w,h);
    }
    paint.fillStyle=`rgba(0,0,0,${settings.dim_percent/100})`;paint.fillRect(0,0,w,h);
    if(ambient.width!==w||ambient.height!==h){ambient.width=w;ambient.height=h;}
    context.imageSmoothingEnabled=true;context.imageSmoothingQuality='high';
    context.drawImage(output,0,0);present(true);lastKey=key;lastConfig=config;reported=false;
  }catch(error){if(!reported){reported=true;dioxus.send(`Ambient background unavailable: ${error.message}`);}}
}
frame=requestAnimationFrame(render);
try {while(true){const next=await dioxus.recv();if(next.stop)break;if(next.pending&&draft)continue;update(next.settings||next);}}
finally {stopped=true;cancelAnimationFrame(frame);if(ambient){delete ambient.keliosAmbientUpdate;ambient.style.visibility='hidden';}prepared.width=prepared.height=output.width=output.height=extended.width=extended.height=0;}
