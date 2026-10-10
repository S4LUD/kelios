// Only source IDs, clipping rectangles and small status values cross IPC.
// Video rendering belongs exclusively to the native GPU composition worker.
const invoke = window.__TAURI__?.core?.invoke;
let stopped = false, raf = 0, dirty = true, inFlight = false;
let signature = '', lastPoll = 0;
const observer = new MutationObserver(() => { dirty = true; });
const resize = new ResizeObserver(() => { dirty = true; });
const changed = () => { dirty = true; };
window.addEventListener('resize', changed);
window.addEventListener('scroll', changed, true);
document.addEventListener('visibilitychange', changed);
observer.observe(document.body, { childList: true, subtree: true, attributes: true,
  attributeFilter: ['class', 'style', 'open'] });
resize.observe(document.documentElement);

function geometry() {
  if (document.hidden) return [];
  // Native composition is above the WebView: never cover its popup/modal UI.
  if (document.querySelector('dialog[open], :popover-open')) return [];
  const ratio = window.devicePixelRatio || 1;
  const result = [];
  for (const canvas of document.querySelectorAll('.source-picker-page canvas[data-source-id]')) {
    const rect = canvas.getBoundingClientRect();
    if (!(rect.width > 0 && rect.height > 0)) continue;
    let left = Math.max(0, rect.left), top = Math.max(0, rect.top);
    let right = Math.min(innerWidth, rect.right), bottom = Math.min(innerHeight, rect.bottom);
    for (let parent = canvas.parentElement; parent; parent = parent.parentElement) {
      const style = getComputedStyle(parent), bounds = parent.getBoundingClientRect();
      if (style.display === 'none' || style.visibility === 'hidden') {right = left; break;}
      if (/(hidden|clip|scroll|auto)/.test(style.overflowX)) {
        left = Math.max(left, bounds.left); right = Math.min(right, bounds.right);
      }
      if (/(hidden|clip|scroll|auto)/.test(style.overflowY)) {
        top = Math.max(top, bounds.top); bottom = Math.min(bottom, bounds.bottom);
      }
    }
    if (!(right > left && bottom > top)) continue;
    const preview = canvas.closest('.source-picker-preview');
    const points = [[(left+right)/2,(top+bottom)/2],
      [left+(right-left)*0.25,top+(bottom-top)*0.25],
      [left+(right-left)*0.75,top+(bottom-top)*0.75]];
    if (points.some(([x,y]) => !preview?.contains(document.elementFromPoint(x,y)))) continue;
    result.push({id: canvas.dataset.sourceId,
      x: rect.left*ratio, y: rect.top*ratio, width: rect.width*ratio, height: rect.height*ratio,
      left: (left-rect.left)*ratio, top: (top-rect.top)*ratio,
      right: (right-rect.left)*ratio, bottom: (bottom-rect.top)*ratio});
  }
  return result;
}
async function tick() {
  if (stopped) return;
  raf = requestAnimationFrame(tick);
  const now = performance.now();
  if (!invoke || inFlight || (!dirty && now-lastPoll < 500)) return;
  dirty = false;
  const tiles = geometry(), next = JSON.stringify(tiles);
  if (next === signature && now-lastPoll < 500) return;
  signature = next; lastPoll = now; inFlight = true;
  try {
    const response = await invoke('sync_gpu_source_previews', {tiles});
    if (stopped) return;
    if (response?.ok) {
      for (const canvas of document.querySelectorAll('.source-picker-page canvas[data-source-id]')) {
        const status = response.data?.[canvas.dataset.sourceId];
        if (status === 1 && !canvas.classList.contains('loaded')) canvas.classList.add('loaded');
        if (status === -1) {
          canvas.classList.remove('loaded');
          const label = canvas.parentElement?.querySelector('span');
          if (label && label.textContent !== 'Preview unavailable') label.textContent = 'Preview unavailable';
        }
      }
    }
  } catch { /* The owned native host may be closing or restarting. */ }
  finally {inFlight = false;}
}
raf = requestAnimationFrame(tick);
while (true) {
  const command = await dioxus.recv();
  if (!command?.stop) continue;
  stopped = true; cancelAnimationFrame(raf);
  observer.disconnect(); resize.disconnect();
  window.removeEventListener('resize', changed);
  window.removeEventListener('scroll', changed, true);
  document.removeEventListener('visibilitychange', changed);
  break;
}
