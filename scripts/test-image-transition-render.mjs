// Optional browser pixel check of the production transition compositor.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const source=readFileSync(new URL('../assets/editor-transitions.js',import.meta.url),'utf8');
const browser=await chromium.launch({channel:'msedge',headless:true});
try {
  const page=await browser.newPage();const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.setContent('<div id="editor-video-preview" data-effect-time="1" data-effect-playing="false"><div id="editor-preview-content" style="width:160px;height:90px"><canvas id="editor-preview-transition"></canvas><span id="editor-transition-status"></span></div></div>');
  await page.evaluate(source=>{
    let receive;
    const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
    window.transitionTask=new AsyncFunction('dioxus',source)({recv:()=>new Promise(resolve=>receive=resolve),send:error=>{throw new Error(error);}});
    window.transitionConfig=value=>receive(value);
    const visual={scale_milli:1000,opacity_milli:1000,position_x_milli:0,position_y_milli:0,crop_left:0,crop_right:0,crop_top:0,crop_bottom:0};
    const image=color=>{const canvas=document.createElement('canvas');canvas.width=160;canvas.height=90;const ctx=canvas.getContext('2d');ctx.fillStyle=color;ctx.fillRect(0,0,160,90);return canvas.toDataURL();};
    const clip=(id,start)=>({id,kind:'image',src:image(id),start,duration:1,source_start:0,source_duration:1,visual});
    window.transitionConfig({fps:30,cuts:[{id:'images',kind:'fade',at:1,before:.2,after:.2,from:clip('red',0),to:clip('blue',1)}]});
  },source);
  await page.waitForFunction(()=>{
    const canvas=document.getElementById('editor-preview-transition');if(canvas.style.display!=='block')return false;
    const pixel=canvas.getContext('2d').getImageData(80,45,1,1).data;return pixel[0]>90&&pixel[2]>90&&pixel[1]<10;
  });
  await page.locator('#editor-video-preview').evaluate(element=>element.setAttribute('inert',''));
  await page.waitForFunction(()=>document.getElementById('editor-preview-transition').style.display==='none');
  await page.locator('#editor-video-preview').evaluate(element=>element.removeAttribute('inert'));
  await page.waitForFunction(()=>document.getElementById('editor-preview-transition').style.display==='block');
  await page.evaluate(async()=>{window.transitionConfig({stop:true});await window.transitionTask;});
  assert.deepEqual(errors,[],'Image compositing, hidden workspace, recovery and teardown must not invoke video-only methods');
  console.log('PASS: real browser image-to-image fade pixels, inactive-workspace pause, recovery and decoder cleanup.');
} finally {await browser.close();}
