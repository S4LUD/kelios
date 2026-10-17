// Shared GPU compositor for the video preview and every gallery sample.
// Top-left pixel coordinates match native xfade expressions. Blur alone uses
// fractional sampling so its stationary diffusion grows without pixel stepping.
function createTransitionRenderer() {
  const surface=document.createElement('canvas');
  const gl=surface.getContext('webgl2',{alpha:false,antialias:false,preserveDrawingBuffer:true});
  if(!gl)throw new Error('WebGL 2 is required for transition previews.');
  const keys=['fade','dip_to_black','white_flash','blur','gauss','slide_left','move_right','move_up','move_down','erase','swipe_left','swipe_right','swipe_up','swipe_down','zoom_in','zoom_out','swirl_in','swirl_out'];
  const shaders=[],textures=[];let program,disposed=false;
  const dispose=()=>{if(disposed)return;disposed=true;for(const t of textures)gl.deleteTexture(t);if(program)gl.deleteProgram(program);for(const s of shaders)gl.deleteShader(s);gl.getExtension('WEBGL_lose_context')?.loseContext();};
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
    vec3 blurPixel(sampler2D image,vec2 point,float envelope,bool gaussian){
      vec3 sum=vec3(0);
      float weights[5]=float[5](1.0,4.0,6.0,4.0,1.0);
      // Symmetric, stationary diffusion: never translate or stretch either image.
      float radius=min(size.x,size.y)*0.008*envelope;
      for(int y=0;y<5;y++)for(int x=0;x<5;x++){
        float weight=gaussian?weights[x]*weights[y]:1.0;
        vec2 samplePoint=clamp(point+radius*vec2(x-2,y-2),vec2(0),size-1.0);
        sum+=weight*texture(image,(samplePoint+0.5)/size).rgb;
      }
      return sum/(gaussian?256.0:25.0);
    }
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
      else if(kind==3||kind==4){float envelope=16.0*q*q*p*p;result=mix(blurPixel(firstImage,point,envelope,kind==4),blurPixel(secondImage,point,envelope,kind==4),smoothstep(0.0,1.0,q));}
      else if(kind==5)result=point.x<size.x*p?readPixel(firstImage,point+vec2(size.x*q,0)):readPixel(secondImage,point-vec2(size.x*p,0));
      else if(kind==6)result=point.x<size.x*q?readPixel(secondImage,point+vec2(size.x*p,0)):readPixel(firstImage,point-vec2(size.x*q,0));
      else if(kind==7)result=point.y<size.y*p?readPixel(firstImage,point+vec2(0,size.y*q)):readPixel(secondImage,point-vec2(0,size.y*p));
      else if(kind==8)result=point.y<size.y*q?readPixel(secondImage,point+vec2(0,size.y*p)):readPixel(firstImage,point-vec2(0,size.y*q));
      else if(kind==9)result=abs(point.x/size.x-0.5)<=q*0.5?b:a;
      else if(kind==10)result=point.x>=size.x*p?b:a;
      else if(kind==11)result=point.x<size.x*q?b:a;
      else if(kind==12)result=point.y>=size.y*p?b:a;
      else if(kind==13)result=point.y<size.y*q?b:a;
      else {bool inward=kind==14||kind==16,swirl=kind>=16;result=mix(readPixel(firstImage,transformed(point,false,inward,swirl)),readPixel(secondImage,transformed(point,true,inward,swirl)),q);}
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
      const index=keys.indexOf(key);if(index<0)throw new Error('Unknown transition style.');
      width=Math.max(2,Math.min(1920,Math.round(width)));height=Math.max(2,Math.min(1080,Math.round(height)));
      if(surface.width!==width||surface.height!==height){surface.width=width;surface.height=height;}
      gl.viewport(0,0,width,height);gl.useProgram(program);
      for(const [i,image] of [first,second].entries()){gl.activeTexture(gl.TEXTURE0+i);gl.bindTexture(gl.TEXTURE_2D,textures[i]);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,gl.RGBA,gl.UNSIGNED_BYTE,image);}
      gl.uniform2f(uniforms.size,width,height);gl.uniform1f(uniforms.progress,progress);gl.uniform1i(uniforms.kind,index);gl.drawArrays(gl.TRIANGLES,0,3);
      return surface;
    }};
  }catch(error){dispose();throw error;}
}
