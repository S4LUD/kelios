import {readRecorderCssSources} from './read-recorder-css-sources.mjs';
import {readEditorCssSources} from './read-editor-css-sources.mjs';
// Real project/header styles, no native app or media capture.
import assert from 'node:assert/strict';
import {readFileSync,mkdtempSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {createRequire} from 'node:module';
const {chromium}=createRequire(import.meta.url)(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const css=['styles.css','recorder.css','editor.css','project_picker.css'].map((name)=>name === 'editor.css' ? readEditorCssSources() : name === 'recorder.css' ? readRecorderCssSources() : readFileSync(new URL(`../assets/${name}`,import.meta.url),'utf8')).join('\n');
const output=mkdtempSync(join(tmpdir(),'kelios-project-batch-'));
const browser=await chromium.launch({headless:true});
try {
  const page=await browser.newPage();
  const titleAnchors=new Map();
  for(const theme of ['dark','light'])for(const width of [320,480,500])for(const mode of ['idle','selected','queue']){
    await page.setViewportSize({width,height:640});
    const selected=mode==='selected';
    const controls=`<span>${selected?2:0} selected</span><button>All</button><button>Clear</button><button class="project-selection-delete" aria-label="Delete">×</button>`;
    const action=mode==='idle'?'':`<button class="project-batch-export" title="Batch export">↗ ${selected?'Export':'Queue'}</button>`;
    await page.setContent(`<html data-theme="${theme}"><head><style>${css}</style></head><body><main class="project-picker-window projects-workspace"><header class="projects-workspace-header ${selected?'has-selection':''}"><div class="projects-workspace-titlebar"><h1>Projects</h1><div class="projects-workspace-actions"><button class="project-selection-toggle">${selected?'Done':'✓ Select'}</button>${action}</div><button aria-label="Refresh">↻</button></div><div class="projects-selection-reveal" data-open="${selected}"><div class="projects-selection-clip" ${selected?'':'inert aria-hidden="true"'}><div class="projects-selection-row"><div class="project-selection-controls">${controls}</div></div></div></div></header><section class="project-picker-content"><div class="project-picker-grid"><article class="project-picker-card"><button class="project-picker-open"><span class="project-picker-thumbnail">Video</span><span class="project-picker-copy"><b>Recording one</b></span></button></article></div></section></main></body></html>`);
    const header=page.locator('header');assert.equal(await header.evaluate(e=>e.scrollWidth>e.clientWidth),false,`${theme}/${width}/${mode} overflow`);
    const title=await page.locator('h1').boundingBox();const actions=await page.locator('.projects-workspace-actions').boundingBox();
    const anchorKey=`${theme}/${width}`;
    if(mode==='idle')titleAnchors.set(anchorKey,{x:title.x,y:title.y});
    else assert.deepEqual({x:title.x,y:title.y},titleAnchors.get(anchorKey),'Selection and export state must not move the title');
    if(selected){const toolbar=await page.locator('.projects-selection-row').boundingBox();assert(toolbar.y>=title.y+title.height,'Selection toolbar opens below the fixed title row');}
    if(mode==='idle')assert.equal(await page.locator('.project-batch-export').count(),0,'No disabled export clutter');
    else {
      const button=page.locator('.project-batch-export');const box=await button.boundingBox();assert(box.height<=33 && box.width>=76,'Export must remain one compact line');
      assert.equal(await button.evaluate(e=>e.scrollWidth>e.clientWidth),false,'Export text must fit');
    }
    for(const button of await header.locator('button').all()){
      const box=await button.boundingBox();assert(box.x>=0 && box.x+box.width<=width,`${width} button bounds`);
      assert.equal(box.height,32,`${theme}/${width}/${mode} header buttons must have matching heights`);
    }
    if(theme==='dark'&&width===500)await page.screenshot({path:join(output,`${mode}.png`)});
  }
  console.log(`PASS: 18 project header layout fixtures. Screenshots: ${output}`);
}finally{await browser.close();}
