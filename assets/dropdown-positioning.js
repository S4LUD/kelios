// Standard dropdowns only. Speed has its own positioning and is never queried.
const entries = new Map();
const gap = 6;
const edge = 8;
let frame = 0;
function owner(menu) {
  if (menu.classList.contains('custom-picker-menu')) {
    const root = menu.closest('.custom-picker');
    return {anchor:root?.querySelector('.custom-picker-trigger'), dismiss:root?.querySelector('.custom-picker-dismiss')};
  }
  if (menu.classList.contains('recorder-source-menu')) {
    return {anchor:menu.closest('.recorder-source-mode')?.querySelector('.recorder-source-chevron'), dismiss:menu.closest('.recorder-mode-bar')?.querySelector('.recorder-source-menu-dismiss')};
  }
  if (menu.classList.contains('annotation-thickness-menu')) {
    return {anchor:menu.closest('.annotation-thickness')?.querySelector('.annotation-thickness-trigger')};
  }
  const root = menu.closest('.editor-project-dropdown');
  return {anchor:root?.querySelector('.editor-project-switcher'), dismiss:root?.querySelector('.editor-project-menu-dismiss')};
}
function place(menu, entry) {
  if (!menu.isConnected || !entry.anchor?.isConnected) return;
  const anchor = entry.anchor.getBoundingClientRect();
  if (!anchor.width || !anchor.height) {(entry.dismiss || entry.anchor).click(); return;}
  // The native popover top layer escapes scroll clipping and transformed panels.
  // Older runtimes retain the trigger-relative CSS fallback.
  if (typeof menu.showPopover !== 'function') return;
  menu.setAttribute('popover', 'manual');
  Object.assign(menu.style, {position:'fixed', inset:'auto', margin:'0', minWidth:'0', transform:'none', animation:'none'});
  const width = Math.min(entry.fieldWidth ? anchor.width : entry.width, innerWidth - edge * 2);
  const above = anchor.top - gap - edge;
  const below = innerHeight - anchor.bottom - gap - edge;
  // Prefer below when the full menu fits; otherwise use the roomier side.
  // A fixed minimum above used to trap top-of-panel menus in tiny scrollboxes.
  menu.style.width = `${width}px`;
  menu.style.maxHeight = `${entry.maxHeight}px`;
  if (!menu.matches(':popover-open')) menu.showPopover();
  const desired = Math.min(entry.maxHeight, menu.scrollHeight || entry.maxHeight);
  const upwards = below < desired && above > below;
  const available = Math.max(0, upwards ? above : below);
  menu.style.width = `${width}px`;
  menu.style.maxWidth = `${width}px`;
  menu.style.maxHeight = `${Math.min(entry.maxHeight, available)}px`;
  if (!menu.matches(':popover-open')) menu.showPopover();
  const height = menu.getBoundingClientRect().height;
  const left = Math.max(edge, Math.min(innerWidth - width - edge, anchor.left + anchor.width / 2 - width / 2));
  menu.style.left = `${left}px`;
  menu.style.top = `${upwards ? anchor.top - gap - height : anchor.bottom + gap}px`;
}
function scan() {
  frame = 0;
  for (const [menu, entry] of entries) {
    if (!menu.isConnected) {sizes?.unobserve(entry.anchor); entries.delete(menu);}
  }
  for (const menu of document.querySelectorAll('.dropdown-menu')) {
    let entry = entries.get(menu);
    if (!entry) {
      const found = owner(menu);
      if (!found.anchor) continue;
      const max = parseFloat(getComputedStyle(menu).maxHeight);
      entry = {...found, width:menu.offsetWidth, maxHeight:Number.isFinite(max) ? max : 260,
        fieldWidth:menu.classList.contains('custom-picker-menu') && !menu.closest('.editor-ai-composer-row')};
      entries.set(menu, entry);
      sizes?.observe(entry.anchor);
    }
    place(menu, entry);
  }
}
function schedule() {if (!frame) frame = requestAnimationFrame(scan);}
function outside(event) {
  // Track action menus are transient, unlike the settings dialogs they open.
  // Capture phase also sees taps on clips that stop pointer propagation.
  // Reuse the close action so Rust owns state and the exit animation; do not
  // consume the event (the outside control must still receive the same tap).
  for (const menu of document.querySelectorAll('#editor-element-context-menu, #editor-video-clip-menu')) {
    if (menu.getAttribute('data-bubble-closing') === 'true') continue;
    const path = event.composedPath?.() ?? [];
    if (!menu.contains(event.target) && !path.includes(menu)) {
      menu.querySelector('.editor-context-close:not(:disabled)')?.click();
    }
  }
  for (const [menu, entry] of entries) {
    if (!menu.isConnected) continue;
    const rect=menu.getBoundingClientRect();
    const inside=event.clientX>=rect.left&&event.clientX<=rect.right&&event.clientY>=rect.top&&event.clientY<=rect.bottom;
    if (!inside && !entry.anchor.contains(event.target)) (entry.dismiss || entry.anchor).click();
  }
}
function escape(event) {
  const open=Array.from(entries).filter(([menu])=>menu.isConnected);
  if (event.key !== 'Escape' || !open.length) return;
  for (const [,entry] of open) (entry.dismiss || entry.anchor).click();
  event.preventDefault(); event.stopPropagation();
}
const sizes = typeof ResizeObserver === 'function' ? new ResizeObserver(schedule) : null;
const changes = new MutationObserver(records => {
  // Ignore recording/playback text updates when no dropdown is open.
  if (entries.size || records.some(record => record.type === 'childList' &&
    Array.from(record.addedNodes).some(node => node.nodeType === 1 &&
      (node.matches('.dropdown-menu') || node.querySelector('.dropdown-menu'))))) schedule();
});
changes.observe(document.body, {childList:true, characterData:true, subtree:true});
window.addEventListener('resize', schedule);
document.addEventListener('scroll', schedule, true);
document.addEventListener('pointerdown', outside, true);
document.addEventListener('keydown', escape, true);
schedule();
try {while (!(await dioxus.recv()).stop) {schedule();}}
finally {
  changes.disconnect(); sizes?.disconnect(); if (frame) cancelAnimationFrame(frame);
  window.removeEventListener('resize', schedule);
  document.removeEventListener('scroll', schedule, true);
  document.removeEventListener('pointerdown', outside, true);
  document.removeEventListener('keydown', escape, true);
  for (const menu of entries.keys()) {try {menu.hidePopover?.();} catch {}}
  entries.clear();
}
