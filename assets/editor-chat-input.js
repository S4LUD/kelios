// Component-owned lifecycle; no input text leaves the DOM.
let observer;
let observed;
let frame = 0;
let lastWidth;
function resize() {
  frame = 0;
  const input = document.getElementById('ai-edit-instruction');
  if (!input || !input.getClientRects().length) return;
  if (observed !== input && typeof ResizeObserver !== 'undefined') {
    observer?.disconnect();
    observed = input;
    lastWidth = undefined;
    observer = new ResizeObserver(entries => {
      const width = entries[0]?.contentRect.width;
      if (width !== lastWidth) { lastWidth = width; schedule(); }
    });
    observer.observe(input);
  }
  const style = getComputedStyle(input);
  const number = value => parseFloat(value) || 0;
  const line = number(style.lineHeight) || number(style.fontSize) * 1.5;
  const padding = number(style.paddingTop) + number(style.paddingBottom);
  const border = number(style.borderTopWidth) + number(style.borderBottomWidth);
  const minimum = line + padding + border;
  const maximum = line * 4 + padding + border;
  input.style.height = 'auto';
  input.style.overflowY = 'hidden';
  const content = input.scrollHeight + border;
  input.style.height = `${Math.min(maximum, Math.max(minimum, content))}px`;
  input.style.overflowY = content > maximum + 1 ? 'auto' : 'hidden';
}
function schedule() {
  if (!frame) frame = requestAnimationFrame(resize);
}
try {
  while (true) {
    const message = await dioxus.recv();
    if (message.stop) break;
    schedule();
  }
} finally {
  if (frame) cancelAnimationFrame(frame);
  observer?.disconnect();
}
