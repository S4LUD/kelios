// Optional real-browser pixel regression. No app data, camera or network calls.
import assert from 'node:assert/strict';
import {readFileSync,mkdirSync,writeFileSync} from 'node:fs';
import {createRequire} from 'node:module';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const {PNG}=require(process.env.KELIOS_PNGJS_MODULE||'pngjs');
// Pass the generated 06-preview*.css too: the asset processor can change CSS
// semantics, so testing only the raw source stylesheet is not sufficient.
const stylesheet=process.argv[2]||new URL('../assets/editor/06-preview.css',import.meta.url);
const css=readFileSync(stylesheet,'utf8');
const browser=await chromium.launch({channel:'msedge',headless:true});
try {
  const page=await browser.newPage({viewport:{width:800,height:500},deviceScaleFactor:1});
  await page.setContent(`<style>${css}</style>
    <div class="editor-preview-content" style="width:640px;height:360px;--preview-content-height:360px">
      <canvas class="editor-preview-media" width="640" height="360" style="width:640px;height:360px"></canvas>
      <div class="editor-preview-overlays"><div id="region" class="editor-preview-overlay-shell element editor-preview-blur-region" style="left:25%;top:25%;width:50%;height:50%;transform:none;--region-blur-sigma:calc(1cqw * 2.000000)"></div></div>
    </div>`);
  await page.evaluate(()=>{
    const ctx=document.querySelector('canvas').getContext('2d');
    for(let x=0;x<640;x+=4){ctx.fillStyle=x%8?'#fff':'#000';ctx.fillRect(x,0,4,360);}
  });
  const region=page.locator('#region');
  assert.equal(await region.evaluate(e=>getComputedStyle(e).backdropFilter),'blur(12.8px)');
  const sample=async()=>PNG.sync.read(await page.locator('.editor-preview-content').screenshot());
  const blurred=await sample();
  // Missing/stale layout variables must not turn blur into a no-op.
  await region.evaluate(e=>e.style.setProperty('--region-blur-sigma','calc(var(--preview-content-width,0px)*0.020000)'));
  assert.equal(await region.evaluate(e=>getComputedStyle(e).backdropFilter),'blur(0px)');
  const legacy=await sample();
  await region.evaluate(e=>e.style.setProperty('--region-blur-sigma','calc(1cqw * 2.000000)'));
  await region.evaluate(e=>e.style.display='none');
  const sharp=await sample();
  function delta(a,b,x0,y0,x1,y1){let sum=0,n=0;for(let y=y0;y<y1;y++)for(let x=x0;x<x1;x++){sum+=Math.abs(a.data[(y*a.width+x)*4]-b.data[(y*b.width+x)*4]);n++;}return sum/n;}
  const inside=delta(sharp,blurred,200,120,440,240),outside=delta(sharp,blurred,10,10,120,300);
  mkdirSync(new URL('../target/ui-qa/',import.meta.url),{recursive:true});
  writeFileSync(new URL('../target/ui-qa/region-blur.png',import.meta.url),PNG.sync.write(blurred));
  assert(delta(sharp,legacy,200,120,440,240)<1,'Reproduce the zero-strength regression');
  await region.evaluate(e=>{e.style.display='';e.parentElement.parentElement.style.width='320px';});
  assert.equal(await region.evaluate(e=>getComputedStyle(e).backdropFilter),'blur(6.4px)','Resizing must update strength without a layout variable');
  assert(inside>40,`Blur must visibly affect the selected area, difference=${inside}`);
  assert(outside<1,`Pixels outside the region must stay unchanged, difference=${outside}`);
  // Exercise an actual decoded video, including the transform/clip styles used
  // by the editor. A canvas-only test cannot catch video compositor regressions.
  const videoPath=fileURLToPath(new URL('../target/ui-qa/region-blur-fixture.mp4',import.meta.url));
  execFileSync(process.env.KELIOS_FFMPEG||'ffmpeg',['-v','error','-y','-f','lavfi','-i','testsrc2=size=640x360:rate=10:duration=0.3','-c:v','libx264','-crf','0','-pix_fmt','yuv420p',videoPath],{windowsHide:true});
  await page.evaluate(async source=>{
    const old=document.querySelector('canvas'),video=document.createElement('video');
    video.className=old.className;video.style.cssText='width:640px;height:360px;clip-path:inset(0% 0% 0% 0%);opacity:1;transform:translate(0%,0%) scale(1)';
    old.parentElement.style.width='640px';old.replaceWith(video);video.muted=true;
    const ready=new Promise((resolve,reject)=>{video.onloadeddata=resolve;video.onerror=reject;});
    video.src=source;await ready;
  },'data:video/mp4;base64,'+readFileSync(videoPath).toString('base64'));
  await region.evaluate(e=>e.style.display='none');
  const videoSharp=await sample();
  await region.evaluate(e=>e.style.display='');
  const videoBlur=await sample();
  const videoInside=delta(videoSharp,videoBlur,200,120,440,240);
  assert(videoInside>5,`Decoded video must visibly blur, difference=${videoInside}`);
  assert(delta(videoSharp,videoBlur,10,10,120,300)<1,'Video outside the region must not change');
  writeFileSync(new URL('../target/ui-qa/region-blur-video.png',import.meta.url),PNG.sync.write(videoBlur));
  console.log(`PASS: decoded video pixels (inside=${videoInside.toFixed(2)}, outside unchanged).`);
  console.log(`PASS: real browser blur pixels (inside=${inside.toFixed(2)}, outside=${outside.toFixed(2)}).`);
} finally {await browser.close();}
