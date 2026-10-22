function showContextHelp(id) {
  const tooltip = document.getElementById(id);
  const trigger = document.getElementById(id + '-button');
  if (!tooltip || !trigger || !trigger.isConnected || !trigger.getClientRects().length || typeof tooltip.showPopover !== 'function') return;
  const registry = window.__keliosInfoTooltips ??= new Map();
  const previous = registry.get(id);
  if (previous) { previous(); return; }
  let frame = 0;
  const close = () => {
    cancelAnimationFrame(frame);
    document.removeEventListener('scroll', schedule, true);
    document.removeEventListener('keydown', keydown, true);
    window.removeEventListener('resize', schedule);
    tooltip.removeEventListener('toggle', toggle);
    registry.delete(id);
    trigger.setAttribute('aria-expanded', 'false');
    trigger.removeAttribute('aria-describedby');
    if (tooltip.matches(':popover-open')) { try { tooltip.hidePopover(); } catch {} }
  };
  const position = () => {
    frame = 0;
    if (!trigger.isConnected || !trigger.getClientRects().length) { close(); return; }
    const anchor = trigger.getBoundingClientRect();
    const box = tooltip.getBoundingClientRect();
    const width = document.documentElement.clientWidth;
    const height = document.documentElement.clientHeight;
    const margin = 12, gap = 7;
    const left = Math.max(margin, Math.min(anchor.right - box.width, width - box.width - margin));
    const below = anchor.bottom + gap;
    const top = below + box.height <= height - margin ? below : Math.max(margin, anchor.top - box.height - gap);
    tooltip.style.left = left + 'px';
    tooltip.style.top = top + 'px';
  };
  function schedule() { cancelAnimationFrame(frame); frame = requestAnimationFrame(position); }
  function keydown(event) {
    if (event.key !== 'Escape') return;
    event.preventDefault(); event.stopPropagation(); close();
    trigger.focus({preventScroll: true});
  }
  function toggle() { if (!tooltip.matches(':popover-open')) close(); }
  // Native auto popovers provide outside-click dismissal and escape overflow
  // clipping, including inside a modal dialog. Dioxus owns the escaped text.
  try { tooltip.showPopover(); } catch { return; }
  trigger.setAttribute('aria-expanded', 'true');
  trigger.setAttribute('aria-describedby', id);
  registry.set(id, close);
  position();
  if (!registry.has(id)) return;
  tooltip.addEventListener('toggle', toggle);
  document.addEventListener('scroll', schedule, true);
  document.addEventListener('keydown', keydown, true);
  window.addEventListener('resize', schedule);
}
