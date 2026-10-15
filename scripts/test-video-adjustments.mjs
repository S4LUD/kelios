// Runtime lifecycle checks, not a substitute for hardware WebGL/WebView QA.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
const source = await readFile(new URL('../assets/video-adjustments.js', import.meta.url), 'utf8');
const panel = await readFile(new URL('../src/app/features/editor/editor_video_adjustments.rs', import.meta.url), 'utf8');
assert(panel.includes('for (property, label) in VideoAdjustmentProperty::ALL {'));
assert(!panel.includes('details {'),'Enhance must display all adjustments without collapsible groups');
assert(!panel.includes('open_section'));
const AsyncFunction = Object.getPrototypeOf(async function () {}).constructor;

function fixture({ unsupported = false } = {}) {
  let draws = 0, uploads = 0, contexts = 0, deleted = 0, id = 0;
  const frames = new Map(), messages = [], queue = [];
  let waiter;
  const gl = new Proxy({
    getShaderParameter: () => true, getProgramParameter: () => true,
    getAttribLocation: () => 0, getUniformLocation: (_, name) => name,
    getParameter: () => 8192, getError: () => 0, NO_ERROR: 0,
    isContextLost: () => false,
    drawArrays: () => draws++, texImage2D: () => uploads++,
    deleteTexture: () => deleted++,
  }, { get(target, key) {
    if (key in target) return target[key];
    if (key.startsWith('create')) return () => ({});
    if (key.toUpperCase() === key) return key;
    return () => {};
  } });
  const canvas = { isConnected: true, width: 0, height: 0, style: {},
    getContext: (_, options) => {
      contexts++;
      assert.equal(options.preserveDrawingBuffer, true, 'Paused frames must remain readable');
      return unsupported ? null : gl;
    }, addEventListener: () => {},
  };
  const media = { id: 'slot-a', videoWidth: 1920, videoHeight: 1080,
    readyState: 4, currentTime: 0, currentSrc: 'recording.mp4', style: { cssText: 'transform:scale(1)' } };
  const classes = new Set();
  const document = { documentElement: {classList: {contains: name => classes.has(name)}},
    getElementById: () => canvas, querySelector: () => media };
  const dioxus = { send: message => messages.push(message), recv: () => {
    if (queue.length) return Promise.resolve(queue.shift());
    return new Promise(resolve => { waiter = resolve; });
  } };
  const task = new AsyncFunction('document', 'dioxus', 'requestAnimationFrame', 'cancelAnimationFrame', source)(
    document, dioxus, callback => { frames.set(++id, callback); return id; }, frame => frames.delete(frame));
  return {
    canvas, media, messages, task, classes,
    get draws() { return draws; }, get uploads() { return uploads; }, get contexts() { return contexts; }, get deleted() { return deleted; },
    async send(config) {
      if (waiter) { const resolve = waiter; waiter = undefined; resolve(config); } else queue.push(config);
      await Promise.resolve(); await Promise.resolve();
    },
    frame() { const [frame, callback] = frames.entries().next().value; frames.delete(frame); callback(); },
  };
}

const config = { enabled: true, lut: new Array(17*17*17*4).fill(255), sharpness: 0.25, grain: 0.02, vignette: 0.2 };
const normal = fixture();
await normal.send({ ...config, enabled: false });
assert.equal(normal.contexts, 0, 'Neutral recordings must not need GPU filtering');
await normal.send(config); normal.frame();
assert.equal(normal.draws, 1); assert.equal(normal.canvas.style.display, 'block');
normal.frame(); assert.equal(normal.draws, 1, 'Paused frames must not be uploaded repeatedly');
await normal.send({ ...config, sharpness: 0.5 }); normal.frame();
assert.equal(normal.contexts, 1, 'A slider update must reuse the GPU runtime');
assert.equal(normal.draws, 2);
normal.media.currentTime = 1; normal.frame(); assert.equal(normal.draws, 3);
await normal.send({ ...config, enabled: false }); normal.frame();
assert.equal(normal.canvas.style.display, 'none', 'Reset must reveal untouched media');
assert.equal(normal.draws, 3);
await normal.send({ stop: true }); await normal.task;
assert.equal(normal.deleted, 2, 'Unmount must release both GPU textures');

const missing = fixture({ unsupported: true });
await missing.send(config);
assert.match(missing.messages[0], /require WebGL 2/);
assert.equal(missing.canvas.style.display, 'none');
await missing.send({ stop: true }); await missing.task;

const removed = fixture();
await removed.send(config); removed.canvas.isConnected = false; removed.frame();
assert.equal(removed.deleted, 2);
await removed.send({ stop: true }); await removed.task;
console.log('Video adjustment runtime lifecycle checks passed. Hardware shader rendering is not covered.');
