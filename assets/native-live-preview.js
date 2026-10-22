// Layout/status IPC only; native renderer reads camera/recording frame slots.
const config=await dioxus.recv();
if (!config?.stop) {
  const invoke=window.__TAURI__.core.invoke;
  // The native layer is transparent. A stale fallback bitmap underneath it
  // would remain visible through the avatar's clear pixels (a second avatar).
  const canvas=document.getElementById(config.canvas);
  if(canvas){canvas.dataset.nativePreview='true';canvas.getContext('2d')?.clearRect(0,0,canvas.width,canvas.height);}
  let stopped=false,raf=0,inFlight=false,lastPoll=0,lastGeometry='',lastRetry=0;
  const finish=(async()=>{
    while(true){const message=await dioxus.recv();if(!message?.stop)continue;
      stopped=true;cancelAnimationFrame(raf);await invoke('stop_native_aux_preview').catch(()=>{});if(canvas)delete canvas.dataset.nativePreview;break;}
  })();
  function rectangle(){
    const canvas=document.getElementById(config.canvas);
    if(!canvas || document.hidden || document.querySelector('dialog[open], :popover-open'))return null;
    const r=canvas.getBoundingClientRect(),s=getComputedStyle(canvas),d=window.devicePixelRatio||1;
    if(r.width<=0||r.height<=0)return null;
    const radius=s.borderTopLeftRadius.split(' ');
    const value=(v,dimension)=>v?.endsWith('%') ? parseFloat(v)*dimension/100 : parseFloat(v)||0;
    return {id:config.canvas,x:r.left*d,y:r.top*d,width:r.width*d,height:r.height*d,
      left:Math.max(0,-r.left)*d,top:Math.max(0,-r.top)*d,
      right:Math.min(r.width,innerWidth-r.left)*d,bottom:Math.min(r.height,innerHeight-r.top)*d,
      cover:s.objectFit==='cover',radius_x:value(radius[0],r.width)*d,radius_y:value(radius[1]||radius[0],r.height)*d};
  }
  async function tick(){
    if(stopped)return;raf=requestAnimationFrame(tick);
    if(inFlight)return;
    const tile=rectangle(),signature=JSON.stringify(tile),now=performance.now();
    if(signature===lastGeometry&&now-lastPoll<250)return;
    lastGeometry=signature;lastPoll=now;inFlight=true;
    try{const reply=await invoke('sync_native_aux_preview',{tile});
      if(!stopped){
        const status=reply?.ok ? reply.data : -1;
        dioxus.send({status});
        if(status<0&&now-lastRetry>=2000){lastRetry=now;await invoke('start_native_aux_preview');lastGeometry='';}
      }
    }catch{if(!stopped)dioxus.send({status:-1});}finally{inFlight=false;}
  }
  try{
    const started=await invoke('start_native_aux_preview');
    if(stopped)await invoke('stop_native_aux_preview').catch(()=>{});
    else if(started?.ok)raf=requestAnimationFrame(tick);
    else {dioxus.send({status:-1});raf=requestAnimationFrame(tick);}
  }catch{if(!stopped)dioxus.send({status:-1});}
  await finish;
}
