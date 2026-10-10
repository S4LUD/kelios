// Animate real layout bounds, not a scaled bitmap. The normal CSS layout
// remains authoritative when the animation finishes or is interrupted.
const config = await dioxus.recv();
const element = document.querySelector(config.selector);
if (element && element.dataset.layoutTransition === config.generation) {
  element.keliosLayoutAnimation?.cancel();
  element.keliosLayoutPlaceholder?.remove();
  delete element.keliosLayoutPlaceholder;
  const previousTransition = element.style.transition;
  element.style.transition = 'none';
  const target = element.getBoundingClientRect();
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches && element.animate) {
    // Restore animates the timeline as a fixed overlay. Reserve its final
    // flex slot so the preview does not grow and then jump when it finishes.
    let placeholder;
    if (config.selector === '#editor-timeline' && !element.classList.contains('expanded')) {
      placeholder = document.createElement('div');
      placeholder.setAttribute('aria-hidden', 'true');
      Object.assign(placeholder.style, {
        height: `${target.height}px`, width: '100%', flex: '0 0 auto',
        minHeight: '0px', visibility: 'hidden', pointerEvents: 'none',
      });
      element.before(placeholder);
      element.keliosLayoutPlaceholder = placeholder;
    }
    const bounds = rect => ({
      position: 'fixed', left: `${rect.left}px`, top: `${rect.top}px`,
      width: `${rect.width}px`, height: `${rect.height}px`,
      right: 'auto', bottom: 'auto', margin: '0px',
      boxSizing: 'border-box', maxWidth: 'none', maxHeight: 'none',
      minWidth: '0px', minHeight: '0px', aspectRatio: 'auto',
      zIndex: config.selector === '#editor-video-preview' ? '1200' : '900',
    });
    const animation = element.animate([bounds(config.from), bounds(target)], {
      duration: 240, easing: 'cubic-bezier(.22, 1, .36, 1)',
    });
    element.keliosLayoutAnimation = animation;
    const clear = () => {
      placeholder?.remove();
      if (element.keliosLayoutAnimation === animation) {
        delete element.keliosLayoutAnimation;
        delete element.keliosLayoutPlaceholder;
      }
    };
    animation.onfinish = clear;
    animation.oncancel = clear;
  }
  element.style.transition = previousTransition;
}
