// One service per WebView. Panels subscribe once, not once per card.
const sampleService=globalThis.__keliosFilterSamples ??= (()=>{
  const clients=new Map(),queue=new Set(),sources=new Map(),samples=new Map(),tables=new Map();
  const sourceBudget=4*1024*1024,sampleBudget=16*1024*1024;
  let running=false;
  const stats={decodes:0,cacheHits:0,completed:0,slices:0,maxSliceMs:0,errors:0};
  const now=()=>globalThis.performance?.now()??Date.now();
  const pause=()=>globalThis.scheduler?.yield?.()??new Promise(resolve=>setTimeout(resolve,0));
  function touch(map,key,value){map.delete(key);map.set(key,value);return value;}
  function trim(map,budget){
    let bytes=0;for(const value of map.values())bytes+=value.pixels?.byteLength??0;
    for(const [key,value] of map){if(bytes<=budget)break;if(!value.pixels)continue;bytes-=value.pixels.byteLength;map.delete(key);}
  }
  const current=entry=>clients.get(entry.owner)?.entries.get(entry.id)===entry;
  const usable=entry=>current(entry)&&entry.visible;
  function state(entry,value){
    entry.canvas.setAttribute?.('data-sample-state',value);
    entry.canvas.closest?.('.editor-filter-card')?.setAttribute('aria-busy',String(value.startsWith('loading')));
  }
  function paint(entry,pixels){
    if(!usable(entry))return;
    const ctx=entry.canvas.getContext('2d');if(!ctx){entry.done=true;state(entry,'error');return;}
    const image=ctx.createImageData(entry.width,entry.height);image.data.set(pixels);
    ctx.putImageData(image,0,0);entry.done=true;state(entry,'ready');
  }
  function fallback(entry,label='No thumbnail'){
    if(!usable(entry))return;
    const ctx=entry.canvas.getContext('2d');if(!ctx){entry.done=true;state(entry,'error');return;}
    ctx.fillStyle='#283046';ctx.fillRect(0,0,entry.width,entry.height);
    ctx.fillStyle='#b5bed1';ctx.font='12px sans-serif';ctx.textAlign='center';
    ctx.fillText(label,entry.width/2,entry.height/2+4);entry.done=true;state(entry,'error');
  }
  async function settings(entry){
    if(!entry.config.enabled || entry.config.lut?.length)return entry.config;
    const key=JSON.stringify(entry.config.cache_key);
    const cached=tables.get(key);if(cached)return touch(tables,key,cached);
    const prepared=await entry.prepare?.(entry.id,entry.config.preset_id);
    if(prepared?.lut?.length!==17*17*17*4)return null;
    const result={...prepared,lut:Uint8ClampedArray.from(prepared.lut)};
    touch(tables,key,result);
    if(tables.size>128)tables.delete(tables.keys().next().value);
    return result;
  }
  function pruneLoads(){
    for(const [key,record] of sources){
      if(record.finished)continue;
      if(![...clients.values()].some(client=>[...client.entries.values()].some(entry=>entry.sourceKey===key))){
        record.cancel();sources.delete(key);
      }
    }
  }
  function load(entry){
    const existing=sources.get(entry.sourceKey);
    if(existing && (existing.failedAt===undefined || now()-existing.failedAt<5000)){
      touch(sources,entry.sourceKey,existing);return existing.promise;
    }
    const img=new Image();let resolve;
    const record={promise:new Promise(done=>resolve=done),pixels:null,cancel:null};
    let deadline;
    const release=()=>{clearTimeout(deadline);img.onload=null;img.onerror=null;img.removeAttribute('src');};
    const failed=()=>{
      release();record.finished=true;record.failedAt=now();resolve(null);
    };
    record.cancel=()=>{release();resolve(null);};
    sources.set(entry.sourceKey,record);stats.decodes++;img.crossOrigin='anonymous';
    img.onload=()=>{
      let pixels=null;
      try{
        if(!img.naturalWidth||!img.naturalHeight)throw new Error('Empty thumbnail');
        const surface=document.createElement('canvas');surface.width=entry.width;surface.height=entry.height;
        const ctx=surface.getContext('2d');
        const scale=Math.max(entry.width/img.naturalWidth,entry.height/img.naturalHeight);
        const w=img.naturalWidth*scale,h=img.naturalHeight*scale;
        ctx.drawImage(img,(entry.width-w)/2,(entry.height-h)/2,w,h);
        pixels=ctx.getImageData(0,0,entry.width,entry.height).data;
      }catch{/* Failed sources are not cached: reopening can retry. */}
      release();
      if(sources.get(entry.sourceKey)!==record){resolve(null);return;}
      record.finished=true;
      if(pixels){record.pixels=pixels;trim(sources,sourceBudget);}else record.failedAt=now();
      resolve(pixels);
    };
    img.onerror=failed;deadline=setTimeout(failed,15000);
    // Bound failed-source records too; they have no pixel byte cost.
    if(sources.size>128)sources.delete(sources.keys().next().value);
    img.src=entry.source;return record.promise;
  }
  async function pump(){
    if(running)return;running=true;
    try{while(queue.size){
      const entry=queue.values().next().value;queue.delete(entry);
      if(!usable(entry)||entry.done)continue;
      try{
      const cached=samples.get(entry.key);
      if(cached){stats.cacheHits++;touch(samples,entry.key,cached);paint(entry,cached.pixels);await pause();continue;}
      if(!entry.source){fallback(entry);continue;}
      const pixels=await load(entry);if(!usable(entry))continue;
      if(!pixels){fallback(entry);continue;}
      const config=await settings(entry);if(!usable(entry))continue;
      if(!config){fallback(entry,'Preview unavailable');continue;}
      const output=config.enabled?new Uint8ClampedArray(pixels.length):pixels;
      if(config.enabled){
        for(let row=0;row<entry.height && usable(entry);){
          const start=now();
          do{
            thumbnailStageRows(pixels,entry.width,entry.height,config,output,row,Math.min(row+2,entry.height));
            row+=2;
          }while(row<entry.height && now()-start<4);
          stats.maxSliceMs=Math.max(stats.maxSliceMs,now()-start);stats.slices++;
          await pause(); // Yield between tiny batches for scrolling/input/paint.
        }
      }
      if(usable(entry)){
        touch(samples,entry.key,{pixels:output});trim(samples,sampleBudget);
        paint(entry,output);stats.completed++;
      }
      await pause();
      }catch{stats.errors++;try{fallback(entry);}catch{/* A detached canvas must not stall other galleries. */}}
    }}finally{running=false;}
  }
  function schedule(entry){if(usable(entry)&&!entry.done){queue.add(entry);void pump();}}
  const observer=typeof IntersectionObserver==='function'?new IntersectionObserver(entries=>{
    for(const change of entries)for(const client of clients.values()){
      const entry=client.byCanvas.get(change.target);if(!entry)continue;
      entry.visible=change.isIntersecting;
      if(!entry.done)state(entry,entry.visible?'loading-visible':'loading');
      schedule(entry);
    }
  },{rootMargin:'80px'}):null;
  function detach(owner){
    const client=clients.get(owner);if(!client)return;
    clients.delete(owner);
    for(const entry of client.entries.values()){observer?.unobserve(entry.canvas);queue.delete(entry);}
    pruneLoads();
  }
  return {
    update(owner,config){
      // Replace atomically: obsolete jobs are invalid before new work runs.
      const old=clients.get(owner),entries=new Map(),byCanvas=new Map();
      for(const card of config.cards){
        const canvas=document.getElementById(card.id);if(!canvas)continue;
        const width=canvas.width||192,height=canvas.height||108;
        const sourceKey=JSON.stringify([config.source,width,height]);
        const key=JSON.stringify([sourceKey,card.cache_key]);
        const previous=old?.entries.get(card.id);
        const entry=previous?.canvas===canvas&&previous.key===key?previous:
          {owner,id:card.id,canvas,width,height,source:config.source,sourceKey,key,config:card,prepare:config.prepare,visible:!observer,done:false};
        if(entry!==previous)state(entry,entry.visible?'loading-visible':'loading');
        entries.set(card.id,entry);byCanvas.set(canvas,entry);
      }
      clients.set(owner,{entries,byCanvas});
      if(old)for(const entry of old.entries.values())if(entries.get(entry.id)!==entry){observer?.unobserve(entry.canvas);queue.delete(entry);}
      for(const entry of entries.values()){if(old?.entries.get(entry.id)!==entry)observer?.observe(entry.canvas);schedule(entry);}
      pruneLoads();
    },detach,
    diagnostics(){return {...stats,clients:clients.size,queued:queue.size,samples:samples.size,tables:tables.size,
      sourceBytes:[...sources.values()].reduce((sum,value)=>sum+(value.pixels?.byteLength??0),0),
      sampleBytes:[...samples.values()].reduce((sum,value)=>sum+value.pixels.byteLength,0)};}
  };
})();
const sampleOwner=Symbol('filter-gallery');
let sampleCatalog=new Map();
const pendingTables=new Map();
let tableRequestSequence=0;
function cancelTables(){for(const pending of pendingTables.values()){clearTimeout(pending.deadline);pending.resolve(null);}pendingTables.clear();}
function prepareTable(id,preset_id){
  return new Promise(resolve=>{
    const token=String(++tableRequestSequence);
    const deadline=setTimeout(()=>{clearTimeout(deadline);pendingTables.delete(token);resolve(null);},15000);
    pendingTables.set(token,{resolve,deadline});
    try{dioxus.send({prepare:token,preset_id});}catch{clearTimeout(deadline);pendingTables.delete(token);resolve(null);}
  });
}
try{while(true){
  const config=await dioxus.recv();if(config.stop)break;
  if(config.prepared){
    const pending=pendingTables.get(config.prepared);if(pending){clearTimeout(pending.deadline);pendingTables.delete(config.prepared);pending.resolve(config.config);}continue;
  }
  if(config.catalog){cancelTables();sampleCatalog=new Map(config.catalog.map(card=>[card.id,card]));continue;}
  sampleService.update(sampleOwner,{...config,prepare:prepareTable,cards:config.cards.map(id=>sampleCatalog.get(id)).filter(Boolean)});
}}
finally{sampleService.detach(sampleOwner);cancelTables();}
