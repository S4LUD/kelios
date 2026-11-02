// Follow streaming output only while the reader stays at the bottom.
// This controller owns its listeners and observers for one chat component.
let thread, mutation, resize, listeners;
let frame = 0, active = false, follow = true, lastTop = 0, expectedTop;
const overflow = () => thread && thread.scrollHeight > thread.clientHeight + 1;
function pause() {
  follow = false;
  expectedTop = undefined;
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
}
function schedule() {
  if (!active || !follow || frame) return;
  frame = requestAnimationFrame(() => {
    frame = 0;
    if (!active || !follow || !thread?.isConnected || !thread.getClientRects().length) return;
    const selection = window.getSelection?.();
    if (selection && !selection.isCollapsed && thread.contains(selection.anchorNode)) return;
    expectedTop = Math.max(0, thread.scrollHeight - thread.clientHeight);
    thread.scrollTop = expectedTop;
    lastTop = thread.scrollTop;
  });
}
function onScroll() {
  const top = thread.scrollTop;
  if (expectedTop !== undefined && Math.abs(top - expectedTop) <= 1) {
    expectedTop = undefined;
  } else if (top < lastTop - 1) {
    pause();
  } else if (thread.scrollHeight - thread.clientHeight - top <= 2) {
    follow = true;
  }
  lastTop = top;
}
function observeSizes() {
  resize?.disconnect();
  resize?.observe(thread);
  for (const child of thread.children) resize?.observe(child);
}
function bind() {
  const next = document.querySelector('.editor-ai-chat-thread');
  if (!next || next === thread) return;
  listeners?.abort(); mutation?.disconnect(); resize?.disconnect();
  thread = next;
  lastTop = thread.scrollTop;
  listeners = new AbortController();
  const options = {passive: true, signal: listeners.signal};
  thread.addEventListener('scroll', onScroll, options);
  thread.addEventListener('wheel', event => {if (event.deltaY < 0 && overflow()) pause();}, options);
  thread.addEventListener('keydown', event => {
    if (['ArrowUp', 'PageUp', 'Home'].includes(event.key) || (event.key === ' ' && event.shiftKey)) pause();
  }, {signal: listeners.signal});
  let touchY;
  thread.addEventListener('touchstart', event => {touchY = event.touches[0]?.clientY;}, options);
  thread.addEventListener('touchmove', event => {
    const y = event.touches[0]?.clientY;
    if (touchY !== undefined && y > touchY && overflow()) pause();
    touchY = y;
  }, options);
  thread.addEventListener('pointerdown', event => {
    if ((event.target === thread || event.target.closest?.('summary')) && overflow()) pause();
  }, options);
  resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(schedule);
  mutation = new MutationObserver(() => {observeSizes(); schedule();});
  mutation.observe(thread, {childList: true, subtree: true, characterData: true});
  observeSizes();
}
try {
  while (true) {
    const message = await dioxus.recv();
    if (message.stop) break;
    active = message.active === true;
    bind();
    if (message.newTurn) follow = true;
    schedule();
  }
} finally {
  if (frame) cancelAnimationFrame(frame);
  listeners?.abort(); mutation?.disconnect(); resize?.disconnect();
}
