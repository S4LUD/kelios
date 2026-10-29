// Shared GPU compositor for the video preview and every gallery sample.
// Top-left pixel coordinates match native xfade expressions. Blur uses the
// browser's dense Gaussian filter, with replicated edges and a continuous sigma.
function createSmoothTransitionBlur(){
  const surface=document.createElement('canvas'),mixed=document.createElement('canvas');
  const context=surface.getContext('2d',{alpha:false}),mix=mixed.getContext('2d',{alpha:false});
  if(!context||!mix||!('filter' in context))throw new Error('Gaussian blur previews are unavailable in this browser.');
  return {dispose(){surface.width=surface.height=mixed.width=mixed.height=1;},render(first,second,progress,width,height){
    if(surface.width!==width||surface.height!==height){surface.width=width;surface.height=height;}
    const q=Math.max(0,Math.min(1,progress)),p=1-q;
    context.filter='none';context.globalAlpha=1;
    if(q===0||q===1){context.drawImage(q===0?first:second,0,0,width,height);return surface;}
    const sigma=Math.min(width,height)*0.025*(16*q*q*p*p),pad=Math.ceil(Math.min(width,height)*0.025*3)+2;
    if(mixed.width!==width+2*pad||mixed.height!==height+2*pad){mixed.width=width+2*pad;mixed.height=height+2*pad;}
    mix.globalAlpha=1;mix.drawImage(first,pad,pad,width,height);
    mix.globalAlpha=q*q*(3-2*q);mix.drawImage(second,pad,pad,width,height);mix.globalAlpha=1;
    // Replicate each outer pixel. Gaussian convolution then preserves bright
    // edges instead of introducing a dark halo from transparent canvas bounds.
    for(const [sx,sy,sw,sh,dx,dy,dw,dh] of [
      [pad,pad,1,height,0,pad,pad,height],[pad+width-1,pad,1,height,pad+width,pad,pad,height],
      [pad,pad,width,1,pad,0,width,pad],[pad,pad+height-1,width,1,pad,pad+height,width,pad],
      [pad,pad,1,1,0,0,pad,pad],[pad+width-1,pad,1,1,pad+width,0,pad,pad],
      [pad,pad+height-1,1,1,0,pad+height,pad,pad],[pad+width-1,pad+height-1,1,1,pad+width,pad+height,pad,pad]
    ])mix.drawImage(mixed,sx,sy,sw,sh,dx,dy,dw,dh);
    context.filter=`blur(${sigma}px)`;context.drawImage(mixed,-pad,-pad);context.filter='none';
    return surface;
  }};
}
function createTransitionRenderer() {
  const surface=document.createElement('canvas');
  const gl=surface.getContext('webgl2',{alpha:false,antialias:false,preserveDrawingBuffer:true});
  if(!gl)throw new Error('WebGL 2 is required for transition previews.');
  const keys=['fade','dip_to_black','white_flash','blur','slide_left','move_right','move_up','move_down','swipe_left','swipe_right','swipe_up','swipe_down','zoom_in','zoom_out','swirl_in','swirl_out'];
  const shaders=[],textures=[];let program,disposed=false,blurRenderer=null;
  const dispose=()=>{if(disposed)return;disposed=true;blurRenderer?.dispose();for(const t of textures)gl.deleteTexture(t);if(program)gl.deleteProgram(program);for(const s of shaders)gl.deleteShader(s);gl.getExtension('WEBGL_lose_context')?.loseContext();};
  try {
    const compile=(type,source)=>{const shader=gl.createShader(type);shaders.push(shader);gl.shaderSource(shader,source);gl.compileShader(shader);if(!gl.getShaderParameter(shader,gl.COMPILE_STATUS))throw new Error(gl.getShaderInfoLog(shader)||'Transition shader compilation failed.');return shader;};
    const vertex=compile(gl.VERTEX_SHADER,`#version 300 es
    void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(p*2.0-1.0,0.0,1.0);}`);
    const fragment=compile(gl.FRAGMENT_SHADER,`#version 300 es
    precision highp float;
    uniform sampler2D firstImage,secondImage;
    uniform vec2 size;
    uniform float progress;
    uniform int kind;
    out vec4 color;
    vec3 readPixel(sampler2D image,vec2 point){return texture(image,(floor(clamp(point,vec2(0),size-1.0))+0.5)/size).rgb;}
    vec2 transformed(vec2 point,bool incoming,bool inward,bool swirl){
      float q=progress,p=1.0-q;
      float scale=inward?(incoming?0.55+0.45*q:1.0+0.8*q):(incoming?1.8-0.8*q:1.0-0.45*q);
      vec2 delta=point-size/2.0;
      if(swirl){float phase=incoming?p:q;float direction=(inward!=incoming)?1.0:-1.0;
        float angle=direction*3.141592653589793*phase*max(0.0,1.0-length(delta)/min(size.x,size.y)/0.8);
        delta=vec2(delta.x*cos(angle)-delta.y*sin(angle),delta.x*sin(angle)+delta.y*cos(angle));}
      return size/2.0+delta/scale;
    }
    void main(){
      vec2 point=vec2(gl_FragCoord.x-0.5,size.y-gl_FragCoord.y-0.5);
      float q=clamp(progress,0.0,1.0),p=1.0-q;
      vec3 a=readPixel(firstImage,point),b=readPixel(secondImage,point),result;
      if(q<=0.0){color=vec4(a,1);return;}if(q>=1.0){color=vec4(b,1);return;}
      if(kind==0)result=mix(a,b,q);
      else if(kind==1||kind==2){result=q<0.5?a*(1.0-2.0*q):b*(2.0*q-1.0);if(kind==2)result+=vec3(1.0-abs(2.0*q-1.0));}
      else if(kind==3)result=mix(a,b,smoothstep(0.0,1.0,q));
      else if(kind==4)result=point.x<size.x*p?readPixel(firstImage,point+vec2(size.x*q,0)):readPixel(secondImage,point-vec2(size.x*p,0));
      else if(kind==5)result=point.x<size.x*q?readPixel(secondImage,point+vec2(size.x*p,0)):readPixel(firstImage,point-vec2(size.x*q,0));
      else if(kind==6)result=point.y<size.y*p?readPixel(firstImage,point+vec2(0,size.y*q)):readPixel(secondImage,point-vec2(0,size.y*p));
      else if(kind==7)result=point.y<size.y*q?readPixel(secondImage,point+vec2(0,size.y*p)):readPixel(firstImage,point-vec2(0,size.y*q));
      else if(kind==8)result=point.x>=size.x*p?b:a;
      else if(kind==9)result=point.x<size.x*q?b:a;
      else if(kind==10)result=point.y>=size.y*p?b:a;
      else if(kind==11)result=point.y<size.y*q?b:a;
      else {bool inward=kind==12||kind==14,swirl=kind>=14;result=mix(readPixel(firstImage,transformed(point,false,inward,swirl)),readPixel(secondImage,transformed(point,true,inward,swirl)),q);}
      color=vec4(result,1);
    }`);
    program=gl.createProgram();gl.attachShader(program,vertex);gl.attachShader(program,fragment);gl.linkProgram(program);
    if(!gl.getProgramParameter(program,gl.LINK_STATUS))throw new Error(gl.getProgramInfoLog(program)||'Transition shader link failed.');
    gl.useProgram(program);
    for(let i=0;i<2;i++){const texture=gl.createTexture();textures.push(texture);gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,texture);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MIN_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_MAG_FILTER,gl.LINEAR);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_S,gl.CLAMP_TO_EDGE);gl.texParameteri(gl.TEXTURE_2D,gl.TEXTURE_WRAP_T,gl.CLAMP_TO_EDGE);}
    gl.uniform1i(gl.getUniformLocation(program,'firstImage'),0);gl.uniform1i(gl.getUniformLocation(program,'secondImage'),1);
    const uniforms=Object.fromEntries(['size','progress','kind'].map(name=>[name,gl.getUniformLocation(program,name)]));
    return {keys,dispose,render(first,second,key,progress,width,height){
      if(disposed||gl.isContextLost())throw new Error('Transition graphics context unavailable. Reopen the panel.');
      if(key==='gauss')key='blur'; // Compatibility only; never offered in the picker.
      const index=keys.indexOf(key);if(index<0)throw new Error('Unknown transition style.');
      width=Math.max(2,Math.min(1920,Math.round(width)));height=Math.max(2,Math.min(1080,Math.round(height)));
      if(key==='blur'){blurRenderer ||= createSmoothTransitionBlur();return blurRenderer.render(first,second,progress,width,height);}
      if(surface.width!==width||surface.height!==height){surface.width=width;surface.height=height;}
      gl.viewport(0,0,width,height);gl.useProgram(program);
      for(const [i,image] of [first,second].entries()){gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,textures[i]);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,image);}
      gl.uniform2f(uniforms.size,width,height);gl.uniform1f(uniforms.progress,progress);gl.uniform1i(uniforms.kind,index);gl.drawArrays(gl.TRIANGLES,0,3);
      return surface;
    }};
  }catch(error){dispose();throw error;}
}
