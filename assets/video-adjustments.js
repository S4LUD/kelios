// Runs in a Dioxus eval. Only numeric, project-owned filter data is supplied.
function update(config) {
  const canvas = document.getElementById('editor-preview-adjusted-frame');
  const report = message => dioxus.send(message);
  if (!canvas) { report(null); return; }
  let state = canvas.keliosAdjustments;
  const filtering = enabled => {
    canvas.parentElement?.classList.toggle('editor-filter-preview-active', enabled);
    if(enabled)document.documentElement.classList.remove('native-editor-active');
  };
  if (!config.enabled) {
    if (state) state.config = config;
    filtering(false);
    canvas.style.display = 'none'; report(null); return;
  }
  try {
    if (!state) {
      // Process offscreen. GPU texture/LUT updates and helper transition draws
      // must never clear or overwrite the currently presented filtered image.
      const processing = document.createElement('canvas');
      const gl = processing.getContext('webgl2', { alpha: false, antialias: false, preserveDrawingBuffer: true });
      if (!gl) throw new Error('Video adjustments require WebGL 2. Update your graphics driver or enable hardware acceleration.');
      const presentation=canvas.getContext('2d',{alpha:false});
      if(!presentation)throw new Error('The filtered video presentation surface is unavailable.');
      const compile = (type, source) => {
        const shader = gl.createShader(type); gl.shaderSource(shader, source); gl.compileShader(shader);
        if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) { const reason = gl.getShaderInfoLog(shader); gl.deleteShader(shader); throw new Error(reason); }
        return shader;
      };
      const vertex = compile(gl.VERTEX_SHADER, `#version 300 es
        in vec2 position; out vec2 uv;
        void main() { uv = (position + 1.0) * 0.5; gl_Position = vec4(position, 0, 1); }`);
      const fragment = compile(gl.FRAGMENT_SHADER, `#version 300 es
        precision highp float; precision highp int; precision highp sampler3D;
        uniform sampler2D sourceFrame; uniform sampler3D colorLut;
        uniform vec2 pixelSize; uniform float sharpness; uniform float grain; uniform float vignette;
        in vec2 uv; out vec4 outputColor;
        void main() {
          vec3 center = texture(sourceFrame, uv).rgb;
          vec3 neighbors = texture(sourceFrame, uv + vec2(pixelSize.x, 0)).rgb
            + texture(sourceFrame, uv - vec2(pixelSize.x, 0)).rgb
            + texture(sourceFrame, uv + vec2(0, pixelSize.y)).rgb
            + texture(sourceFrame, uv - vec2(0, pixelSize.y)).rgb;
          vec3 sharpened = clamp(center * (1.0 + sharpness * 4.0) - neighbors * sharpness, 0.0, 1.0);
          vec3 color = texture(colorLut, (sharpened * 16.0 + 0.5) / 17.0).rgb;
          vec2 sourceUv = vec2(uv.x, 1.0 - uv.y);
          float radius = dot((sourceUv - 0.5) * 2.0, (sourceUv - 0.5) * 2.0) / 2.0;
          float falloff = clamp((radius - 0.2) / 0.8, 0.0, 1.0);
          uvec2 size = uvec2(textureSize(sourceFrame, 0));
          uint x = uint(gl_FragCoord.x); uint y = size.y - 1u - uint(gl_FragCoord.y);
          uint seed = (x * 1973u) ^ (y * 9277u) ^ 0x68bc21ebu;
          seed = (seed ^ (seed >> 16u)) * 0x7feb352du;
          seed = (seed ^ (seed >> 15u)) * 0x846ca68bu;
          seed ^= seed >> 16u;
          float noise = (round((float((seed & 65535u) + (seed >> 16u)) / 65535.0 - 1.0) * grain * 255.0 + 128.0) - 128.0) / 255.0;
          float mask = round((1.0 - vignette * falloff * falloff) * 255.0) / 255.0;
          vec3 base = color * mask;
          // Tone-aware monochrome grain preserves black/white and fades in
          // smoothly toward midtones instead of lifting shadows with dust.
          outputColor = vec4(clamp(base + noise * 4.0 * base * (1.0 - base), 0.0, 1.0), 1);
        }`);
      const program = gl.createProgram(); gl.attachShader(program, vertex); gl.attachShader(program, fragment); gl.linkProgram(program);
      gl.deleteShader(vertex); gl.deleteShader(fragment);
      if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(program));
      gl.useProgram(program);
      const buffer = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 1,-1, -1,1, -1,1, 1,-1, 1,1]), gl.STATIC_DRAW);
      const location = gl.getAttribLocation(program, 'position'); gl.enableVertexAttribArray(location); gl.vertexAttribPointer(location, 2, gl.FLOAT, false, 0, 0);
      const source = gl.createTexture(); const lut = gl.createTexture();
      gl.activeTexture(gl.TEXTURE0); gl.bindTexture(gl.TEXTURE_2D, source);
      for (const p of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T]) gl.texParameteri(gl.TEXTURE_2D, p, gl.CLAMP_TO_EDGE);
      for (const p of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_2D, p, gl.NEAREST);
      gl.uniform1i(gl.getUniformLocation(program, 'sourceFrame'), 0);
      gl.activeTexture(gl.TEXTURE1); gl.bindTexture(gl.TEXTURE_3D, lut);
      for (const p of [gl.TEXTURE_WRAP_S, gl.TEXTURE_WRAP_T, gl.TEXTURE_WRAP_R]) gl.texParameteri(gl.TEXTURE_3D, p, gl.CLAMP_TO_EDGE);
      for (const p of [gl.TEXTURE_MIN_FILTER, gl.TEXTURE_MAG_FILTER]) gl.texParameteri(gl.TEXTURE_3D, p, gl.LINEAR);
      gl.uniform1i(gl.getUniformLocation(program, 'colorLut'), 1);
      state = canvas.keliosAdjustments = { gl, program, buffer, source, lut, config, lastKey: null, frame: 0,
        videoOwner:null, videoFrame:0, videoRequest:0, videoListeners:[], hasFrame:false, disposed:false, maxTextureSize:gl.getParameter(gl.MAX_TEXTURE_SIZE) };
      const cancelVideo = () => {
        if (state.videoRequest && state.videoOwner?.cancelVideoFrameCallback)
          state.videoOwner.cancelVideoFrameCallback(state.videoRequest);
        for(const [name,callback] of state.videoListeners)state.videoOwner?.removeEventListener?.(name,callback);
        state.videoListeners=[];
        state.videoRequest=0;state.videoOwner=null;
      };
      const trackVideo = media => {
        if (state.videoOwner===media) return;
        cancelVideo();state.videoFrame=0;
        state.videoOwner=media;
        if(!media)return;
        const refreshed=()=>{state.lastKey=null;state.renderFrame?.();};
        const seeking=()=>{state.lastKey=null;};
        for(const [name,callback] of [['seeked',refreshed],['loadeddata',refreshed],['playing',refreshed],['load',refreshed],['seeking',seeking]]){
          media.addEventListener?.(name,callback);state.videoListeners.push([name,callback]);
        }
        if (typeof media.requestVideoFrameCallback !== 'function') return;
        const decoded = () => {
          if (state.disposed || state.videoOwner!==media) return;
          state.videoFrame++;
          state.renderFrame?.();
          if(!state.disposed&&state.videoOwner===media)state.videoRequest=media.requestVideoFrameCallback(decoded);
        };
        state.videoRequest=media.requestVideoFrameCallback(decoded);
      };
      const cleanup = () => {
        state.disposed=true;cancelVideo();filtering(false);
        cancelAnimationFrame(state.frame); gl.deleteTexture(source); gl.deleteTexture(lut); gl.deleteBuffer(buffer); gl.deleteProgram(program);
        if(state.clipLut)gl.deleteTexture(state.clipLut);
        if(state.intermediate)gl.deleteTexture(state.intermediate);
        if(state.framebuffer)gl.deleteFramebuffer(state.framebuffer);
        canvas.keliosAdjustments = null;
      };
      state.cleanup = cleanup;
      const stage = (settings, clip) => {
        let texture=lut;
        if(clip){
          texture=state.clipLut ||= gl.createTexture();
        }
        gl.activeTexture(gl.TEXTURE1);gl.bindTexture(gl.TEXTURE_3D,texture);
        const key=clip?'clipStage':'trackStage';
        if(state[key]!==settings){
          gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,false);
          for(const p of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T,gl.TEXTURE_WRAP_R])gl.texParameteri(gl.TEXTURE_3D,p,gl.CLAMP_TO_EDGE);
          for(const p of [gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])gl.texParameteri(gl.TEXTURE_3D,p,gl.LINEAR);
          gl.texImage3D(gl.TEXTURE_3D,0,gl.RGBA8,17,17,17,0,gl.RGBA,gl.UNSIGNED_BYTE,new Uint8Array(settings.lut));
          state[key]=settings;
        }
        for(const name of ['sharpness','grain','vignette'])gl.uniform1f(gl.getUniformLocation(program,name),settings[name]);
      };
      const drawMedia = media => {
        const width=media.videoWidth||media.naturalWidth,height=media.videoHeight||media.naturalHeight;
        if(width>state.maxTextureSize||height>state.maxTextureSize)throw new Error('This video exceeds the GPU texture size supported by this device.');
        if(processing.width!==width||processing.height!==height){processing.width=width;processing.height=height;}
        gl.viewport(0,0,width,height);gl.useProgram(program);
        gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,source);gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL,true);
        if(state.textureWidth!==width||state.textureHeight!==height){
          gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,width,height,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
          state.textureWidth=width;state.textureHeight=height;
        }
        gl.texSubImage2D(gl.TEXTURE_2D,0,0,0,gl.RGBA,gl.UNSIGNED_BYTE,media);
        gl.uniform2f(gl.getUniformLocation(program,'pixelSize'),1/width,1/height);
        const clip=state.config.clip_filters?.[media.dataset?.clipId];
        if(clip?.enabled){
          if(!state.intermediate){
            state.intermediate=gl.createTexture();state.framebuffer=gl.createFramebuffer();
            gl.bindTexture(gl.TEXTURE_2D,state.intermediate);
            for(const p of [gl.TEXTURE_WRAP_S,gl.TEXTURE_WRAP_T])gl.texParameteri(gl.TEXTURE_2D,p,gl.CLAMP_TO_EDGE);
            for(const p of [gl.TEXTURE_MIN_FILTER,gl.TEXTURE_MAG_FILTER])gl.texParameteri(gl.TEXTURE_2D,p,gl.NEAREST);
          }
          if(state.intermediateWidth!==width||state.intermediateHeight!==height){
            gl.bindTexture(gl.TEXTURE_2D,state.intermediate);gl.texImage2D(gl.TEXTURE_2D,0,gl.RGBA,width,height,0,gl.RGBA,gl.UNSIGNED_BYTE,null);
            state.intermediateWidth=width;state.intermediateHeight=height;
          }
          gl.bindFramebuffer(gl.FRAMEBUFFER,state.framebuffer);gl.framebufferTexture2D(gl.FRAMEBUFFER,gl.COLOR_ATTACHMENT0,gl.TEXTURE_2D,state.intermediate,0);
          if(gl.checkFramebufferStatus(gl.FRAMEBUFFER)!==gl.FRAMEBUFFER_COMPLETE)throw new Error('Clip adjustment framebuffer is unavailable.');
          gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,source);stage(clip,true);gl.drawArrays(gl.TRIANGLES,0,6);
          gl.bindFramebuffer(gl.FRAMEBUFFER,null);gl.activeTexture(gl.TEXTURE0);gl.bindTexture(gl.TEXTURE_2D,state.intermediate);
        }else{gl.bindFramebuffer(gl.FRAMEBUFFER,null);}
        stage(state.config,false);gl.drawArrays(gl.TRIANGLES,0,6);
        if(gl.getError()!==gl.NO_ERROR)throw new Error('The GPU could not render this video frame.');
        return processing;
      };
      state.drawMedia=drawMedia;
      const renderFrame = () => {
        if(state.disposed)return;
        if (!canvas.isConnected) { cleanup(); return; }
        if (gl.isContextLost()) { canvas.style.display = 'none'; cleanup(); return; }
        const media = document.querySelector('[data-editor-video-active="true"]')
          || document.querySelector('#editor-preview-content > img.editor-preview-media');
        trackVideo(media);
        const width = media?.videoWidth || media?.naturalWidth || 0;
        const height = media?.videoHeight || media?.naturalHeight || 0;
        const applies=state.config.enabled&&media&&(state.config.track_enabled!==false||state.config.clip_filters?.[media.dataset?.clipId]?.enabled);
        if (!applies) {
          canvas.style.display = 'none';state.hasFrame=false;filtering(false);return;
        }
        // Seeking temporarily removes HAVE_CURRENT_DATA. Never uncover the raw
        // video or clear/resize the last good filtered buffer during that gap.
        if(!width||!height||media.seeking||(media.readyState!==undefined&&media.readyState<2)){
          canvas.style.display=state.hasFrame?'block':'none';filtering(state.hasFrame);return;
        }
        // Copy the video's live zoom/crop/layout, never the cursor/caption layers.
        for(const property of ['clip-path','opacity','transform-origin','transform'])
          canvas.style.setProperty(property,media.style.getPropertyValue(property));
        canvas.style.position = 'absolute'; canvas.style.zIndex = '2'; canvas.style.pointerEvents = 'none';
        canvas.style.transition='none';
        canvas.style.width = '100%'; canvas.style.height = '100%'; canvas.style.objectFit = 'contain';
        // A playback clock changes between decoded frames. Use actual decoder
        // notifications to avoid repeatedly uploading/rendering the same frame.
        const nativeHidden=document.documentElement.classList.contains('native-editor-active');
        const frameKey=nativeHidden ? (media.getVideoPlaybackQuality?.().totalVideoFrames ?? media.currentTime ?? 0)
          : (typeof media.requestVideoFrameCallback==='function' ? state.videoFrame : (media.currentTime || 0));
        const key = `${media.id}:${media.dataset?.clipId}:${media.currentSrc || media.src}:${frameKey}:${state.version}`;
        if (key !== state.lastKey) {
          try {
            const completed=drawMedia(media);
            if(canvas.width!==width||canvas.height!==height){canvas.width=width;canvas.height=height;}
            presentation.drawImage(completed,0,0,width,height);
            state.presentationSerial=(state.presentationSerial||0)+1;
            state.hasFrame=true;
            state.lastKey = key;
          } catch (error) { canvas.style.display = 'none'; report(`Video adjustment preview failed: ${error.message}`); cleanup(); return; }
        }
        canvas.style.display='block';
        filtering(true);
      };
      state.renderFrame=renderFrame;
      const render=()=>{renderFrame();if(!state.disposed)state.frame=requestAnimationFrame(render);};
      processing.addEventListener('webglcontextlost', event => { event.preventDefault(); report('Video adjustment preview lost its GPU context. Reopen the editor to restore it.'); }, { once: true });
      state.frame = requestAnimationFrame(render);
    }
    state.config = config; state.version = (state.version || 0) + 1;
    // Commit a complete frame in this task, not a LUT update now followed by a
    // presentation change on a later animation frame. Pending decodes keep the
    // previous presentation untouched.
    state.renderFrame();
    report(null);
  } catch (error) { canvas.style.display = 'none'; report(`Video adjustment preview failed: ${error.message}`); }
}
while (true) {
  const config = await dioxus.recv();
  if (config.stop) {
    const canvas = document.getElementById('editor-preview-adjusted-frame');
    canvas?.keliosAdjustments?.cleanup();
    break;
  }
  update(config);
}
