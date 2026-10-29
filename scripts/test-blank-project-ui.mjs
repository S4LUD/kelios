// Optional isolated layout check; never calls Tauri or creates a user project.
import assert from 'node:assert/strict';
import {readFileSync,mkdirSync} from 'node:fs';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
const require=createRequire(import.meta.url);
const {chromium}=require(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const css=['assets/styles.css','assets/project_picker.css'].map(path=>readFileSync(new URL('../'+path,import.meta.url),'utf8')).join('\n');
const browser=await chromium.launch({channel:'msedge',headless:true});
try {
  for(const width of [500,1280]) for(const populated of [false,true]) {
    const page=await browser.newPage({viewport:{width,height:640},deviceScaleFactor:1});
    await page.setContent(`<html data-theme="dark"><style>${css}</style><body><main class="project-picker-window projects-workspace">
      <header class="projects-workspace-header"><div class="projects-workspace-titlebar"><h1>Projects</h1><div class="projects-workspace-actions">
      <button type="button" class="project-create"><svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor"><path d="M12 5v14M5 12h14"/></svg>New project</button>
      ${populated?'<button class="project-selection-toggle">Select</button>':''}</div><button class="projects-refresh" aria-label="Refresh projects">↻</button></div></header>
      <section class="project-picker-content"><div class="project-picker-empty"><h2>No projects yet</h2><p>Create a project or record your screen to get started.</p></div></section>
      </main></body></html>`);
    const boxes=await page.locator('.projects-workspace-titlebar').evaluate(row=>[...row.querySelectorAll('h1,button')].map(e=>({text:e.textContent,rect:e.getBoundingClientRect().toJSON()})));
    for(let i=0;i<boxes.length;i++) {
      assert(boxes[i].rect.x>=0&&boxes[i].rect.right<=width,`Header control must fit at ${width}px: ${boxes[i].text}`);
      if(i)assert(boxes[i].rect.left>=boxes[i-1].rect.right,`Header controls must not overlap at ${width}px`);
    }
    const button=page.locator('.project-create');
    const height=(await button.boundingBox()).height;
    await button.evaluate(e=>{e.textContent='Creating…';e.disabled=true;});
    assert.equal((await button.boundingBox()).height,height,'Busy state must not shift the header');
    assert.equal(await button.isDisabled(),true);
    if(width===500&&populated){mkdirSync(new URL('../target/ui-qa/',import.meta.url),{recursive:true});await page.screenshot({path:fileURLToPath(new URL('../target/ui-qa/blank-project-header.png',import.meta.url))});}
    await page.close();
  }
  console.log('PASS: New project header at compact/maximized sizes, empty/populated library and stable disabled loading state.');
} finally {await browser.close();}
