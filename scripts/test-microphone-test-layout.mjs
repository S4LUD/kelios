import {readRecorderCssSources} from './read-recorder-css-sources.mjs';
// Render the mic-test layout with the app's real styles, without starting
// Kelios or accessing a microphone. Requires Playwright and installed Chromium.
import assert from 'node:assert/strict';
import { readFileSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createRequire } from 'node:module';
const require = createRequire(import.meta.url);
const { chromium } = require(process.env.KELIOS_PLAYWRIGHT_MODULE || 'playwright');
const source = readFileSync(new URL('../src/app/components/microphone_test.rs', import.meta.url), 'utf8');
assert(source.includes('class: "format-row mic-test"'), 'Mic test must inherit settings-row spacing');
const player = readFileSync(new URL('../src/app/components/microphone_sample_player.rs', import.meta.url), 'utf8');
assert(!player.includes('controls:'), 'Sample player must not expose built-in browser controls');
assert(player.includes('hidden: true') && player.includes('onended:') && player.includes('oninput:'));
const css = ['styles.css', 'recorder.css'].map(name => name === 'recorder.css' ? readRecorderCssSources() : readFileSync(new URL(`../assets/${name}`, import.meta.url), 'utf8')).join('\n');
const output = mkdtempSync(join(tmpdir(), 'kelios-mic-layout-'));
const browser = await chromium.launch({ headless: true });
try {
    const page = await browser.newPage();
    for (const theme of ['dark', 'light']) for (const width of [320, 480]) {
        await page.setViewportSize({ width, height: 440 });
        await page.setContent(`<html data-theme="${theme}"><head><style>${css}</style></head><body>
          <main class="settings-page" style="padding:12px; width:100%; min-width:0">
          <section class="settings-panel">
            <div class="panel-heading"><h3>Audio</h3><p>Microphone and system sound sources</p></div>
            <div class="format-row"><span class="format-label">Noise suppression</span><button style="background:var(--surface);color:var(--text-soft)">DeepFilterNet3</button></div>
            <div class="format-row mic-test"><div class="mic-test-heading">
              <div class="setting-copy"><span class="format-label">Test microphone</span><span class="setting-note">Record and listen with your voice settings.</span></div>
              <button class="mic-test-action"><span class="mic-test-action-icon"></span><span class="action-label">Record test</span></button>
            </div><div class="mic-test-details">
              <div class="mic-test-status">DeepFilterNet3 · Standard</div>
              <div class="mic-test-playback" role="group" aria-label="Microphone sample player">
                <button class="mic-test-play" aria-label="Play sample">▶</button>
                <input class="mic-test-seek" type="range" min="0" max="30" value="9" aria-label="Sample playback position">
                <span class="mic-test-time">0:09 / 0:30</span>
                <audio class="mic-test-player" hidden></audio>
              </div></div></div>
            <div class="format-row"><span class="format-label">System audio</span><span>Off</span></div>
          </section></main></body></html>`);
        const measurements = await page.evaluate(() => {
            const row = document.querySelector('.mic-test');
            const adjacent = row.previousElementSibling;
            const label = row.querySelector('.format-label');
            const button = row.querySelector('.mic-test-action');
            const r = row.getBoundingClientRect(), b = button.getBoundingClientRect();
            const style = getComputedStyle(row), adjacentStyle = getComputedStyle(adjacent);
            return { left: style.paddingLeft, right: style.paddingRight, adjacentLeft: adjacentStyle.paddingLeft,
                inset: label.getBoundingClientRect().left - r.left, buttonRight: b.right - r.left,
                width: r.width, buttonHeight: b.height, overflow: document.documentElement.scrollWidth > innerWidth,
                background: getComputedStyle(button).backgroundColor, accent: getComputedStyle(document.documentElement).getPropertyValue('--accent').trim() };
        });
        assert.equal(measurements.left, measurements.adjacentLeft);
        assert.equal(measurements.left, '16px'); assert.equal(measurements.right, '16px');
        assert(measurements.inset >= 16); assert(measurements.buttonRight <= measurements.width - 15);
        assert.equal(measurements.buttonHeight, 34); assert.equal(measurements.overflow, false);
        const boxes = [];
        for (const label of ['Record test', 'Opening…', 'Stop', 'Stopping…', 'Processing…', 'Record again']) {
            await page.locator('.action-label').evaluate((element, label) => { element.textContent = label; }, label);
            boxes.push(await page.locator('.mic-test-action').boundingBox());
        }
        for (const box of boxes) assert.deepEqual(box, boxes[0], 'Button must not move or resize across phases');
        const playerBounds = await page.locator('.mic-test-playback').boundingBox();
        assert(playerBounds.x >= 28 && playerBounds.x + playerBounds.width <= width - 27);
        assert.equal(await page.locator('audio').evaluate(audio => audio.controls), false);
        if (theme === 'dark' && width === 480) await page.screenshot({ path: join(output, 'dark.png') });
    }
    await page.setViewportSize({ width: 480, height: 650 });
    const sections = ['General', 'Recording', 'Audio', 'Camera', 'Cursor', 'Smart Zoom', 'License', 'Feedback'];
    await page.setContent(`<html data-theme="dark"><head><style>${css}</style></head><body>
      <main class="settings-page"><header class="settings-screen-header"><div class="settings-back-area"><h1>Settings</h1></div><span class="settings-version">Kelios v0.2.0</span></header>
      <div class="settings-page-content"><nav class="settings-menu">${sections.map(label => `<button class="settings-menu-button"><span>${label}</span><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 6 6 6-6 6"/></svg></button>`).join('')}</nav></div></main></body></html>`);
    assert.equal(await page.locator('.settings-menu-button').count(), 8);
    assert.equal(await page.locator('.settings-menu-button').first().evaluate(button => getComputedStyle(button).backgroundColor), 'rgba(255, 255, 255, 0.07)');
    await page.screenshot({ path: join(output, 'settings-menu.png') });
    console.log('PASS: stable button bounds across six phases, custom player, alignment and no overflow at 320/480px in both themes; lighter themed settings menu.');
    console.log(`Screenshot: ${join(output, 'dark.png')}`);
    console.log(`Settings menu: ${join(output, 'settings-menu.png')}`);
} finally { await browser.close(); }
