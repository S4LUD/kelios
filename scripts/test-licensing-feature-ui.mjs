import {readRecorderCssSources} from './read-recorder-css-sources.mjs';
import {readEditorCssSources} from './read-editor-css-sources.mjs';
// Rendered layout/focus checks using the real styles. No app, credentials,
// microphone, provider request, or production license activation is involved.
import assert from 'node:assert/strict';
import { readFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRequire } from 'node:module';
const { chromium } = createRequire(import.meta.url)(process.env.KELIOS_PLAYWRIGHT_MODULE || 'playwright');
const css = ['styles.css','recorder.css','editor.css'].map((file) => file === 'editor.css' ? readEditorCssSources() : file === 'recorder.css' ? readRecorderCssSources() : readFileSync(new URL(`../assets/${file}`,import.meta.url),'utf8')).join('\n');
const output = mkdtempSync(join(tmpdir(),'kelios-pro-ui-'));
const browser = await chromium.launch({ headless:true });
try {
  const page = await browser.newPage();
  for (const theme of ['dark','light']) for (const width of [320,480]) {
    await page.setViewportSize({width,height:680});
    await page.setContent(`<html data-theme="${theme}"><style>${css}</style><body>
      <main class="editor-window"><section class="editor-export-modal editor-export-quality-modal" style="width:calc(100% - 24px);margin:12px">
        <h2>Choose export quality</h2><div class="editor-export-modal-actions editor-export-quality-actions">
          <label class="free-export-choice"><input id="free-choice" type="checkbox"><span>Free-compatible export: no Smart Zoom, default cursor and camera shape. Saved edits stay unchanged.</span></label>
          <button class="secondary">Cancel</button><button id="upgrade">Activate Pro</button>
        </div></section></main>
      <dialog id="pro-activation-dialog" class="license-dialog pro-activation-dialog" aria-labelledby="pro-title">
        <div class="license-dialog-heading"><h3 id="pro-title">Activate Pro</h3><button class="license-dialog-close" aria-label="Close">×</button></div>
        <p class="pro-activation-copy">High-quality export requires Pro. Standard export up to 720p remains available for Free.</p>
        <p class="pro-activation-copy">Your recordings and projects stay available. Pro unlocks advanced exports, Smart Zoom export, AI editing and styling.</p>
        <form><label for="pro-license-key">License key</label><input id="pro-license-key" placeholder="Enter your license key" autocomplete="off" autofocus>
          <div class="license-form-actions"><button id="not-now" type="button" class="license-secondary">Not now</button><button type="submit">Activate</button></div></form>
      </dialog></body></html>`);
    const choice = await page.locator('.free-export-choice').boundingBox();
    const footer = await page.locator('.editor-export-quality-actions').boundingBox();
    assert(choice.x >= footer.x && choice.x+choice.width <= footer.x+footer.width+1);
    await page.locator('#free-choice').check();
    await page.locator('#upgrade').focus();
    await page.locator('dialog').evaluate(dialog => dialog.showModal());
    assert.equal(await page.evaluate(() => document.activeElement.id),'pro-license-key');
    const box = await page.locator('dialog').boundingBox();
    assert(box.x >= 15 && box.x+box.width <= width-15 && box.y >= 19 && box.y+box.height <= 661);
    assert.equal(await page.locator('dialog').evaluate(dialog => dialog.scrollWidth > dialog.clientWidth),false);
    await page.locator('#pro-license-key').fill('synthetic-not-a-license');
    const key = await page.locator('#pro-license-key').inputValue();
    assert.equal(key,'synthetic-not-a-license');
    if(theme==='dark' && width===480) await page.screenshot({path:join(output,'activation.png')});
    await page.locator('dialog').evaluate(dialog => dialog.close());
    assert.equal(await page.locator('#free-choice').isChecked(),true,'Closing activation must retain export choice');
  }
  console.log('PASS: activation focus, dialog/Free-export layout, retained choices at 320/480px in both themes.');
  console.log(`Screenshot: ${join(output,'activation.png')}`);
} finally { await browser.close(); }
