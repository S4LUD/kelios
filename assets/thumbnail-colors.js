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
function thumbnailColors(pixels, width, height, stages) {
  let data=pixels;
  for(const stage of stages) {
    if(!stage.enabled)continue;
    const output=new Uint8ClampedArray(data.length);
    const at=(x,y,c)=>data[(Math.max(0,Math.min(height-1,y))*width+Math.max(0,Math.min(width-1,x)))*4+c];
    for(let y=0;y<height;y++)for(let x=0;x<width;x++) {
      const rgb=[0,1,2].map(c=>at(x,y,c)*(1+stage.sharpness*4)
        -(at(x-1,y,c)+at(x+1,y,c)+at(x,y-1,c)+at(x,y+1,c))*stage.sharpness);
      const radius=(((x+.5)/width-.5)**2+((y+.5)/height-.5)**2)*2;
      const falloff=Math.max(0,Math.min(1,(radius-.2)/.8));
      const mask=Math.round((1-stage.vignette*falloff*falloff)*255)/255;
      const sx=Math.floor((x*2+1)*1920/(width*2)),sy=Math.floor((y*2+1)*1080/(height*2));
      const seed=(sx*1973+sy*9277)%65521;
      const noise=Math.round((((seed*(seed%17)+19)%101)/100-.5)*stage.grain*255+128)-128;
      for(let c=0;c<3;c++)output[(y*width+x)*4+c]=Math.round(thumbnailLut(stage.lut,...rgb,c)*mask+noise);
      output[(y*width+x)*4+3]=255;
    }
    data=output;
  }
  return data;
}
