import {readRecorderCssSources} from './read-recorder-css-sources.mjs';
import {readEditorCssSources} from './read-editor-css-sources.mjs';
// Geometry fixtures using the shipped CSS. No app launch or provider traffic.
import assert from 'node:assert/strict';
import {readFileSync,mkdtempSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {createRequire} from 'node:module';
const {chromium}=createRequire(import.meta.url)(process.env.KELIOS_PLAYWRIGHT_MODULE||'playwright');
const css=['styles.css','recorder.css','editor.css'].map((file)=>file === 'editor.css' ? readEditorCssSources() : file === 'recorder.css' ? readRecorderCssSources() : readFileSync(new URL(`../assets/${file}`,import.meta.url),'utf8')).join('\n');
const output=mkdtempSync(join(tmpdir(),'kelios-creator-ui-'));
const browser=await chromium.launch({headless:true});
try {
  const page=await browser.newPage();
  const cases={
    captions:`<label>Audio track<select><option>Microphone</option></select></label><p class="editor-panel-hint">English · On-device transcription</p><p class="editor-panel-hint">Your audio stays on this device—no API key, upload, or provider charges.</p><div class="creator-progress"><progress value="2" max="8"></progress><span>Generating… 2 / 8 chunks</span></div>`,
    cleanup:`<nav class="creator-tool-tabs"><button aria-pressed="true">Cleanup</button><button>Presets</button></nav><article class="creator-candidate"><label class="creator-consent"><input type="checkbox"><span><strong>1.4s – 3.2s</strong><p>Local voice-activity and amplitude assessment</p><small>May be intentional. Preview before removing.</small></span></label><button>Preview in editor</button></article>`,
    presets:`<label>Preset name<input value="My channel"></label><article class="creator-preset-row"><strong>A reasonably long channel name</strong><button>Preview</button><button>Delete</button></article><div class="creator-preset-preview"><div class="creator-color-swatch" style="background:#324965"></div><p>Portrait · outline captions · 150% cursor</p><button>Apply preset</button></div>`,
    queue:`<fieldset><legend>Output formats</legend><label class="creator-consent"><input type="checkbox">Portrait</label></fieldset><p>Actual composed previews appear here before crop approval.</p><article class="creator-candidate"><strong>My recording · Portrait</strong><p>running</p><progress value="300" max="1000"></progress></article>`
  };
  for(const theme of ['dark','light']) for(const width of [320,480,900]) for(const [name,content] of Object.entries(cases)) {
    await page.setViewportSize({width,height:720});
    await page.setContent(`<html data-theme="${theme}"><head><style>${css}</style></head><body><dialog class="creator-dialog"><header><h2>${name}</h2><button class="creator-dialog-close" aria-label="Close">×</button></header><div class="creator-dialog-body">${content}</div><footer><button>Cancel</button><button class="app-primary-action">${name==='queue'?'Choose folder and export':'Continue'}</button></footer></dialog></body></html>`);
    await page.locator('dialog').evaluate(d=>d.showModal());
    const box=await page.locator('dialog').boundingBox();assert(box.x>=14 && box.x+box.width<=width-14,`${name}/${width}/${theme} bounds: ${JSON.stringify(box)}`);
    assert.equal(await page.locator('dialog').evaluate(d=>d.scrollWidth>d.clientWidth),false,`${name}/${width}/${theme} overflow`);
    const padding=await page.locator('.creator-dialog-body').evaluate(body=>parseFloat(getComputedStyle(body).paddingLeft));assert(padding>=20,'Body needs consistent padding');
    if(width===480&&theme==='dark')await page.screenshot({path:join(output,`${name}.png`)});
  }
  console.log(`PASS: 24 creator dialog/theme/viewport fixtures. Screenshots: ${output}`);
} finally {await browser.close();}
