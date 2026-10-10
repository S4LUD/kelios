// Component-owned event bridge: no polling and no synthetic typing timer.
let unlisten, frame = 0, stopped = false;
const pending = new Map();
function flush() {
  frame = 0;
  if (stopped) return;
  for (const update of pending.values()) dioxus.send(update);
  pending.clear();
}
const finished = (async () => {
  while (true) {
    const command = await dioxus.recv();
    if (!command?.stop) continue;
    stopped = true;
    if (frame) cancelAnimationFrame(frame);
    pending.clear();
    unlisten?.();
    break;
  }
})();
try {
  unlisten = await window.__TAURI__.event.listen('kelios-ai-stream', event => {
    const p = event.payload;
    if (stopped || !p || typeof p.request_id !== 'string' || p.request_id.length > 128
      || typeof p.sequence !== 'string' || !/^\d{1,20}$/.test(p.sequence)
      || typeof p.text !== 'string' || p.text.length > 16384
      || typeof p.thinking !== 'string' || p.thinking.length > 16384) return;
    const previous = pending.get(p.request_id);
    if (previous && BigInt(previous.sequence) >= BigInt(p.sequence)) return;
    pending.set(p.request_id, p);
    if (pending.size > 4) pending.delete(pending.keys().next().value);
    if (!frame) frame = requestAnimationFrame(flush);
  }, {target: {kind: 'WebviewWindow', label: 'main'}});
  if (stopped) unlisten();
  else dioxus.send({ready: true});
} catch {
  if (!stopped) dioxus.send({error: 'Could not initialize the chat stream listener.'});
}
await finished;
