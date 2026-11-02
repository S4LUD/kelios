// Component-owned event bridge: no polling and no synthetic typing timer.
let unlisten, frame = 0, stopped = false;
const pending = new Map();
function validTools(tools) {
  return Array.isArray(tools) && tools.length<=32 && tools.every(tool=>tool && typeof tool.name==='string'
    && /^[a-z][a-z0-9_]{0,79}$/.test(tool.name) && Number.isInteger(tool.thinking_offset)
    && tool.thinking_offset>=0 && tool.thinking_offset<=16384 && typeof tool.finished==='boolean');
}
function validRounds(rounds) {
  return Array.isArray(rounds) && rounds.length<=8 && rounds.every((round,index)=>round && round.id===index
    && typeof round.text==='string' && round.text.length<=16384 && typeof round.thinking==='string' && round.thinking.length<=16384
    && validTools(round.tool_activity)) && rounds.reduce((count,round)=>count+round.tool_activity.length,0)<=32;
}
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
      || typeof p.thinking !== 'string' || p.thinking.length > 16384
      || (p.active_tool != null && (typeof p.active_tool !== 'string' || !/^[a-z][a-z0-9_]{0,79}$/.test(p.active_tool)))
      || (p.tool_activity != null && !validTools(p.tool_activity))
      || (p.response_rounds != null && !validRounds(p.response_rounds))
      || (p.visual_approval != null && (typeof p.visual_approval.id !== 'string' || p.visual_approval.id.length > 128
        || typeof p.visual_approval.description !== 'string' || p.visual_approval.description.length > 1024))) return;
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
