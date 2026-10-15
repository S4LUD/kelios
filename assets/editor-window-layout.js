// Native window chrome owns this attribute (also covers OS maximize gestures).
const root = document.documentElement;
let previous;
const publish = () => {
  const maximized = root.getAttribute('data-window-maximized') === 'true';
  if (maximized !== previous) { previous = maximized; dioxus.send(maximized); }
};
const observer = new MutationObserver(publish);
observer.observe(root, {attributes: true, attributeFilter: ['data-window-maximized']});
try {
  publish();
  await dioxus.recv();
} finally {
  observer.disconnect();
}
