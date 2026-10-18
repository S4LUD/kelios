// Static background: one normalized image, redrawn only on settings or resize.
// No playback clock, video decoder, or per-frame rendering work.
const canvas=document.getElementById('editor-preview-pattern');
const context=canvas?.getContext('2d',{alpha:false});
let config={},image=null,loading=null,source='',generation=0,stopped=false,draft=false;
function render() {
  if(stopped||!canvas?.isConnected||!context)return;
  canvas.style.display=config.enabled?'block':'none';
  if(!config.enabled||!config.settings)return;
  const rect=canvas.getBoundingClientRect(),ratio=Math.min(devicePixelRatio||1,2,4096/rect.width,4096/rect.height);
  const w=Math.max(2,Math.round(rect.width*ratio)),h=Math.max(2,Math.round(rect.height*ratio));
  if(!rect.width||!rect.height)return;
  // A replacement is decoded before discarding the last valid image.
  canvas.width=w;canvas.height=h;
  context.fillStyle='#'+Number(config.color||0).toString(16).padStart(6,'0');context.fillRect(0,0,w,h);
  if(!image)return;
  const settings=config.settings,side=Math.max(2,Math.floor(Math.min(w,h)*settings.size_percent/100));
  const cell=side+Math.floor(side*settings.spacing_percent/100),inset=Math.floor((cell-side)/2);
  const tile=document.createElement('canvas');tile.width=cell;tile.height=cell;
  const paint=tile.getContext('2d');paint.imageSmoothingEnabled=true;paint.imageSmoothingQuality='high';
  paint.drawImage(image,inset,inset,side,side);
  context.fillStyle=context.createPattern(tile,'repeat');context.fillRect(0,0,w,h);
}
function receive(message) {
  const keepDraft=draft&&message.pending&&message.source===config.source;
  config={...message,settings:keepDraft?config.settings:message.settings};
  if(!keepDraft)draft=false;
  if(config.source!==source) {
    source=config.source;const current=++generation;
    if(loading){loading.onload=null;loading.onerror=null;loading.src='';loading=null;}
    if(!source){image=null;render();return;}
    const candidate=new Image();loading=candidate;
    candidate.onload=()=>{
      if(stopped||current!==generation)return;
      loading=null;image=candidate;render();
    };
    candidate.onerror=()=>{
      if(stopped||current!==generation)return;
      loading=null;image=null;render();dioxus.send('Canvas pattern image could not be loaded. Replace the image or reopen the project.');
    };
    candidate.src=source;
  }
  render();
}
if(canvas)canvas.keliosPatternUpdate=settings=>{config={...config,settings};draft=true;render();};
const observer=typeof ResizeObserver==='function'?new ResizeObserver(render):null;
if(canvas)observer?.observe(canvas);
try {while(true){const message=await dioxus.recv();if(message.stop)break;receive(message);}}
finally {stopped=true;++generation;observer?.disconnect();if(loading){loading.onload=null;loading.onerror=null;loading.src='';}if(canvas){delete canvas.keliosPatternUpdate;canvas.style.display='none';}image=null;}
