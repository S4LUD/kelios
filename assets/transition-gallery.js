// A single shared GPU context for the entire gallery, not one per card.
const gallery=document.querySelector(typeof keliosTransitionGalleryRoot==='string'?keliosTransitionGalleryRoot:'.editor-transition-gallery');
const cardSelector='.editor-transition-card, .timeline-transition-marker';
const renderedKinds=new WeakMap();
let renderer=null,frame=0,hovered=null,started=0,stopped=false;
const first=document.createElement('canvas'),second=document.createElement('canvas');
for(const [canvas,incoming] of [[first,false],[second,true]]){
  canvas.width=192;canvas.height=116;const ctx=canvas.getContext('2d');
  const sky=ctx.createLinearGradient(0,0,0,116);sky.addColorStop(0,incoming?'#c37680':'#427da0');sky.addColorStop(1,incoming?'#f2c59b':'#b9dce3');ctx.fillStyle=sky;ctx.fillRect(0,0,192,116);
  ctx.fillStyle=incoming?'#ffe3ac':'#ffefc2';ctx.beginPath();ctx.arc(incoming?42:142,25,13,0,Math.PI*2);ctx.fill();
  ctx.fillStyle=incoming?'#804d68':'#244961';ctx.beginPath();ctx.moveTo(0,116);
  for(const [x,y] of (incoming?[[0,80],[38,55],[86,85],[142,32],[192,75]]:[[0,83],[60,28],[110,75],[147,46],[192,83]]))ctx.lineTo(x,y);
  ctx.lineTo(192,116);ctx.fill();
}
function draw(canvas,progress){
  const ctx=canvas.getContext('2d');if(!ctx)return;
  if(canvas.dataset.transitionKind==='none'){ctx.drawImage(first,0,0);ctx.save();ctx.beginPath();ctx.rect(96,0,96,116);ctx.clip();ctx.drawImage(second,0,0);ctx.restore();return;}
  try {renderer ||= createTransitionRenderer();ctx.drawImage(renderer.render(first,second,canvas.dataset.transitionKind,progress,192,116),0,0);}
  catch {ctx.drawImage(first,0,0);ctx.fillStyle='#fff';ctx.font='12px sans-serif';ctx.fillText('Preview unavailable',8,106);canvas.title='Animated preview unavailable on this graphics device.';}
}
function scan(){for(const canvas of gallery?.querySelectorAll('canvas[data-transition-kind]')||[]){
  if(renderedKinds.get(canvas)===canvas.dataset.transitionKind)continue;
  draw(canvas,0.35);renderedKinds.set(canvas,canvas.dataset.transitionKind);
}}
function animate(now){frame=0;if(stopped||!hovered?.isConnected||document.hidden||gallery?.closest('[inert]'))return;
  // Hold both endpoints briefly; disable animation for reduced-motion users.
  const progress=Math.max(0,Math.min(1,((now-started)%2100-300)/1500));draw(hovered,progress);frame=requestAnimationFrame(animate);
}
function enter(event){const card=event.target.closest(cardSelector);const canvas=card?.querySelector('canvas');if(!canvas||canvas===hovered)return;leave();hovered=canvas;started=performance.now();
  if(!matchMedia('(prefers-reduced-motion: reduce)').matches)frame=requestAnimationFrame(animate);
}
function leave(){if(frame)cancelAnimationFrame(frame);frame=0;if(hovered?.isConnected)draw(hovered,0.35);hovered=null;}
function out(event){if(!gallery?.contains(event.relatedTarget)||event.target.closest(cardSelector)!==event.relatedTarget?.closest?.(cardSelector))leave();}
const observer=new MutationObserver(()=>{if(!hovered?.isConnected)leave();scan();});
if(gallery){observer.observe(gallery,{childList:true,subtree:true,attributes:true,attributeFilter:['data-transition-kind']});gallery.addEventListener('pointerover',enter);gallery.addEventListener('pointerout',out);gallery.addEventListener('focusin',enter);gallery.addEventListener('focusout',out);}
document.addEventListener('visibilitychange',leave);
scan();
try{while(!(await dioxus.recv()).stop){}}
finally{stopped=true;leave();observer.disconnect();renderer?.dispose();document.removeEventListener('visibilitychange',leave);if(gallery){gallery.removeEventListener('pointerover',enter);gallery.removeEventListener('pointerout',out);gallery.removeEventListener('focusin',enter);gallery.removeEventListener('focusout',out);}}
