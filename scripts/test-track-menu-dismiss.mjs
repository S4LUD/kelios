import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

// Execute the actual capture handler without a desktop or synthetic screenshots.
const source = readFileSync(new URL('../assets/dropdown-positioning.js', import.meta.url), 'utf8');
const handler = source.slice(source.indexOf('function outside(event)'), source.indexOf('\nfunction escape(event)'));
assert.match(source, /addEventListener\('pointerdown', outside, true\)/);
assert.match(source, /removeEventListener\('pointerdown', outside, true\)/);
for (const kind of ['caption', 'element', 'audio', 'video', 'speed']) {
  const inside = {}, outside = {};
  let closed = 0, closing = false;
  const menu = {
    getAttribute: () => String(closing),
    contains: target => target === inside,
    querySelector: selector => {
      assert.equal(selector, '.editor-context-close:not(:disabled)');
      return {click: () => closed++};
    },
  };
  const document = {querySelectorAll: selector => {
    assert.equal(selector, '#editor-element-context-menu, #editor-video-clip-menu');
    return [menu]; // Settings dialogs are deliberately not included.
  }};
  const dismiss = vm.runInNewContext(`${handler}; outside`, {document, entries:new Map()});
  const event = target => ({target, composedPath: () => [target],
    preventDefault: () => assert.fail('Outside taps must reach their target'),
    stopPropagation: () => assert.fail('Outside taps must reach their target')});
  dismiss(event(inside));
  assert.equal(closed, 0, `${kind}: inside actions stay usable`);
  dismiss({...event(outside), composedPath: () => [outside, menu]});
  assert.equal(closed, 0, `${kind}: composed-path inside interaction stays open`);
  dismiss(event(outside));
  assert.equal(closed, 1, `${kind}: outside pointer closes the menu`);
  closing = true;
  dismiss(event(outside));
  assert.equal(closed, 1, `${kind}: closing animations are not restarted`);
}
for (const path of ['src/app/features/editor/element_editor.rs', 'src/app/features/editor/timeline_tracks/clip_menu.rs']) {
  assert.match(readFileSync(new URL('../' + path, import.meta.url), 'utf8'), /class:"editor-context-close"/);
}
console.log('PASS: track action menus dismiss on outside pointers without blocking taps or closing settings dialogs.');
