// Optional browser layout check using production styles and tooltip behavior.
import assert from 'node:assert/strict';
import {readFileSync,mkdirSync} from 'node:fs';
import {createRequire} from 'node:module';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const css=['assets/styles.css','assets/editor/03-workspace.css','assets/editor/04-panels.css','assets/editor/06-preview.css','assets/editor/09-creator.css','assets/overlays/02-floating-controls.css'].map(read).join('\n');
const hint=id=>`<span class="context-help"><button id="${id}-button" class="context-help-toggle" type="button" aria-label="About ${id}" aria-controls="${id}" aria-expanded="false"><span aria-hidden="true"><svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor"><circle cx="12" cy="12" r="9"/><path d="M12 11v6m0-10v2"/></svg></span></button><span id="${id}" class="context-help-tooltip" role="tooltip" popover="auto">Optional explanation, shown only when requested.</span></span>`;
const browser=await chromium.launch({channel:'msedge',headless:true});
try {
  for(const width of [280,360,500]) {
    const page=await browser.newPage({viewport:{width:width+40,height:800},deviceScaleFactor:1});
    await page.setContent(`<style>${css}body{padding:20px}.fixture{width:${width}px;display:flex;flex-direction:column;gap:18px;padding:16px;background:#23252d;color:#eee}.row{min-width:0}.context-help-heading label{font-size:12px}</style><main class="fixture editor-tools-body">
      <div class="context-help-heading row"><h3>Enhance voice</h3>${hint('voice')}</div>
      <div class="context-help-heading row"><span class="context-help-label">Blur region controls</span>${hint('blur')}</div>
      <div class="context-help-action row"><button class="app-primary-action">Import Kelios recording</button>${hint('import')}</div>
      <div class="setting-copy row"><span class="format-label">Mirror camera</span>${hint('mirror')}</div>
      <div class="context-help-heading row"><label class="caption-word-toggle"><input id="word-toggle" type="checkbox">Word highlight</label>${hint('word')}</div>
      <div class="context-help-heading row"><span class="context-help-label">Background installation with a longer heading</span>${hint('download')}</div>
      </main>`);
    for(const row of await page.locator('.row').all()) {
      const rects=await row.evaluate(e=>{
        const a=e.firstElementChild.getBoundingClientRect(),b=e.querySelector('.context-help-toggle').getBoundingClientRect();
        return {label:{left:a.left,right:a.right,top:a.top,bottom:a.bottom},icon:{left:b.left,right:b.right,top:b.top,bottom:b.bottom},overflow:e.scrollWidth>e.clientWidth};
      });
      assert(!rects.overflow,`No horizontal overflow at ${width}px`);
      assert(rects.icon.left>=rects.label.right-1,`Info must follow its label at ${width}px`);
      assert(Math.abs((rects.icon.top+rects.icon.bottom)-(rects.label.top+rects.label.bottom))<3,`Info must share the row's vertical center at ${width}px`);
    }
    const button=page.locator('#word-button');
    assert.equal(await button.evaluate(e=>getComputedStyle(e).backgroundColor),'rgba(0, 0, 0, 0)');
    await page.evaluate(source=>{globalThis.showInfo=eval('('+source+')');document.querySelector('#word-button').onclick=()=>showInfo('word');},read('assets/context-help.js'));
    await button.click();
    assert.equal(await page.locator('#word-toggle').isChecked(),false,'Help must not toggle word highlighting');
    assert.equal(await page.locator('#word').evaluate(e=>e.matches(':popover-open')),true);
    await page.locator('#word-toggle').click();
    assert.equal(await page.locator('#word-toggle').isChecked(),true,'The actual checkbox remains functional');
    if(width===360){mkdirSync(new URL('../target/ui-qa/',import.meta.url),{recursive:true});await page.screenshot({path:new URL('../target/ui-qa/info-layout.png',import.meta.url).pathname.replace(/^\/([A-Za-z]:)/,'$1')});}
    await page.close();
  }
  console.log('PASS: inline help at 280/360/500px, unboxed icons, no overflow and no accidental checkbox toggle.');
} finally {await browser.close();}
