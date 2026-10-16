// Source thumbnails only; use the same quantized trilinear LUT as preview/export.
let generation=0, pending=null;
function sample(lut,r,g,b,channel) {
  const coords=[r,g,b].map(value=>value*16/255), low=coords.map(Math.floor), f=coords.map((value,i)=>value-low[i]);
  let value=0;
  for(let z=0;z<2;z++) for(let y=0;y<2;y++) for(let x=0;x<2;x++) {
    const index=(Math.min(16,low[2]+z)*289+Math.min(16,low[1]+y)*17+Math.min(16,low[0]+x))*4+channel;
    value+=lut[index]*(x?f[0]:1-f[0])*(y?f[1]:1-f[1])*(z?f[2]:1-f[2]);
  }
  return Math.round(value);
}
function release(){if(pending){pending.onload=null;pending.onerror=null;pending.removeAttribute('src');pending=null;}}
try {while(true){
  const config=await dioxus.recv();generation++;release();if(config.stop)break;
  const token=generation;
  const canvas=document.getElementById(config.id),context=canvas?.getContext('2d');if(!context)continue;
  const fallback=()=>{context.fillStyle='#283046';context.fillRect(0,0,192,108);context.fillStyle='#b5bed1';context.font='12px sans-serif';context.textAlign='center';context.fillText('No thumbnail',96,58);};
  fallback();if(!config.source)continue;
  const img=new Image();pending=img;img.crossOrigin='anonymous';
  img.onload=()=>{if(token!==generation)return;
    try {const scale=Math.max(192/img.naturalWidth,108/img.naturalHeight),w=img.naturalWidth*scale,h=img.naturalHeight*scale;
      context.drawImage(img,(192-w)/2,(108-h)/2,w,h);
      const pixels=context.getImageData(0,0,192,108),data=pixels.data;
      for(let i=0;i<data.length;i+=4){const r=data[i],g=data[i+1],b=data[i+2];for(let c=0;c<3;c++)data[i+c]=sample(config.lut,r,g,b,c);}
      context.putImageData(pixels,0,0);
    }catch{fallback();}
  };
  img.onerror=fallback;img.src=config.source;
}}finally{generation++;release();}
