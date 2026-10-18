// Thumbnail-sized CPU equivalent of the preview's quantized LUT/spatial stages.
// The supplied LUTs come from VideoAdjustments::lut(), never CSS approximations.
function thumbnailLut(lut, r, g, b, channel) {
  const coords=[r,g,b].map(v=>Math.max(0,Math.min(255,v))*16/255);
  const low=coords.map(Math.floor), f=coords.map((v,i)=>v-low[i]);
  let value=0;
  for(let z=0;z<2;z++)for(let y=0;y<2;y++)for(let x=0;x<2;x++) {
    const index=(Math.min(16,low[2]+z)*289+Math.min(16,low[1]+y)*17+Math.min(16,low[0]+x))*4+channel;
    value+=lut[index]*(x?f[0]:1-f[0])*(y?f[1]:1-f[1])*(z?f[2]:1-f[2]);
  }
  return value;
}
// Also used in small row slices by the gallery queue. Coordinates and neighbor
// reads remain full-image based, so slicing cannot introduce seams or alter grain.
function thumbnailStageRows(data, width, height, stage, output, first=0, last=height) {
    const at=(x,y,c)=>data[(Math.max(0,Math.min(height-1,y))*width+Math.max(0,Math.min(width-1,x)))*4+c];
    for(let y=first;y<last;y++)for(let x=0;x<width;x++) {
      const rgb=[0,1,2].map(c=>at(x,y,c)*(1+stage.sharpness*4)
        -(at(x-1,y,c)+at(x+1,y,c)+at(x,y-1,c)+at(x,y+1,c))*stage.sharpness);
      const radius=(((x+.5)/width-.5)**2+((y+.5)/height-.5)**2)*2;
      const falloff=Math.max(0,Math.min(1,(radius-.2)/.8));
      const mask=Math.round((1-stage.vignette*falloff*falloff)*255)/255;
      let seed=(Math.imul(x,1973)^Math.imul(y,9277)^0x68bc21eb)>>>0;
      seed=Math.imul(seed^(seed>>>16),0x7feb352d)>>>0;
      seed=Math.imul(seed^(seed>>>15),0x846ca68b)>>>0;
      seed=(seed^(seed>>>16))>>>0;
      const noise=Math.round((((seed&65535)+(seed>>>16))/65535-1)*stage.grain*255+128)-128;
      for(let c=0;c<3;c++) {
        const base=thumbnailLut(stage.lut,...rgb,c)*mask;
        output[(y*width+x)*4+c]=Math.round(base+noise*4*(base/255)*(1-base/255));
      }
      output[(y*width+x)*4+3]=255;
    }
}
function thumbnailColors(pixels, width, height, stages) {
  let data=pixels;
  for(const stage of stages) {
    if(!stage.enabled)continue;
    const output=new Uint8ClampedArray(data.length);
    thumbnailStageRows(data,width,height,stage,output);
    data=output;
  }
  return data;
}
