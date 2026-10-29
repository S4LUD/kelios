// Optional Edge/Playwright pixel checks; no native backend or user media.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {createRequire} from 'node:module';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const source=readFileSync(new URL('../assets/transition-effects.js',import.meta.url),'utf8');
const browser=await chromium.launch({channel:'msedge',headless:true});
try {
  const page=await browser.newPage({viewport:{width:1280,height:720}});
  const result=await page.evaluate(source=>{
    const create=new Function(`${source};return createTransitionRenderer;`)();const renderer=create();
    const input=document.createElement('canvas');input.width=192;input.height=128;const ctx=input.getContext('2d');
    for(let y=0;y<128;y++)for(let x=0;x<192;x++) {ctx.fillStyle=(Math.floor((y<64?x:y)/4)%2)?'#fff':'#000';ctx.fillRect(x,y,1,1);}
    const stats=canvas=>{const data=canvas.getContext('2d').getImageData(0,0,192,128).data;
      return [16,80].map(top=>{const values=[];for(let y=top;y<top+32;y++)for(let x=24;x<168;x++)values.push(data[(y*192+x)*4]);
        const mean=values.reduce((a,b)=>a+b)/values.length;return Math.sqrt(values.reduce((sum,value)=>sum+(value-mean)**2,0)/values.length);});};
    const contrast=[0,.1,.2,.3,.4,.5,.6,.7,.8,.9,1].map(progress=>stats(renderer.render(input,input,'blur',progress,192,128)));
    const white=document.createElement('canvas');white.width=192;white.height=128;const w=white.getContext('2d');w.fillStyle='#fff';w.fillRect(0,0,192,128);
    const edges=[...renderer.render(white,white,'blur',.5,192,128).getContext('2d').getImageData(0,0,1,1).data];
    const target=document.createElement('canvas');target.width=192;target.height=128;const out=target.getContext('2d');
    const gpu=[];for(const key of renderer.keys) {out.drawImage(renderer.render(input,input,key,.35,192,128),0,0);gpu.push(key);}
    const legacy=stats(renderer.render(input,input,'gauss',.5,192,128));
    renderer.dispose();return {contrast,edges,gpu,legacy};
  },source);
  assert.equal(result.gpu.length,16);assert(!result.gpu.includes('gauss'));
  for(let axis=0;axis<2;axis++) {
    assert(result.contrast[0][axis]>120&&result.contrast[10][axis]>120);
    assert(result.contrast[5][axis]<18,'Detailed stripes must diffuse on both axes');
    for(let index=1;index<=5;index++)assert(result.contrast[index][axis]<=result.contrast[index-1][axis]+1,'Blur strength must grow smoothly toward the cut');
    for(let index=0;index<=5;index++)assert(Math.abs(result.contrast[index][axis]-result.contrast[10-index][axis])<2,'Blur must recover symmetrically');
    assert(Math.abs(result.legacy[axis]-result.contrast[5][axis])<1);
  }
  assert(result.edges.slice(0,3).every(value=>value>250),'Gaussian blur must not darken bright outer edges');
  const css=['assets/styles.css','assets/editor/07-timeline.css','assets/editor/10-dock.css'].map(path=>readFileSync(new URL('../'+path,import.meta.url),'utf8')).join('\n');
  for(const compact of [false,true]) {
    const tracks=['media','audio','recorded','captions'].map(kind=>{
      const recorded=kind==='recorded',tag=recorded?'div':'button';
      return `<div class="timeline-track-row ${recorded?'timeline-recorded-audio-row':''}"><div class="timeline-track-label">${kind}</div><div class="timeline-lane"><${tag} class="timeline-clip ${recorded?'timeline-recorded-audio-clip':''}" style="left:10%;width:40%">${kind}</${tag}></div><div class="timeline-add-spacer"></div></div>`;
    }).join('');
    await page.setContent(`<style>${css}</style><div class="editor-window"><section class="editor-timeline ${compact?'compact':''}"><div class="timeline-grid">${tracks}</div></section></div>`);
    const rows=await page.locator('.timeline-track-row').evaluateAll(rows=>rows.map(row=>({
      lane:row.querySelector('.timeline-lane').getBoundingClientRect().toJSON(),
      clip:row.querySelector('.timeline-clip').getBoundingClientRect().toJSON(),
      label:row.querySelector('.timeline-track-label').getBoundingClientRect().toJSON(),
    })));
    for(let i=0;i<rows.length;i++) {assert.equal(rows[i].label.height,rows[i].lane.height);if(i)assert.equal(rows[i].clip.top-rows[i-1].clip.bottom,6,'Track gaps must be 6px in normal and compact density');}
    assert.equal(rows[0].clip.height,compact?30:46,'Normal clips must retain their readable height');
  }
  console.log('PASS: real Gaussian preview pixels on both axes, smooth symmetric ramp, sharp endpoints, clean edges, legacy Gauss compatibility, 16 shader styles, and measured 6px track gaps at both densities.');
} finally {await browser.close();}
