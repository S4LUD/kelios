const dialog = document.getElementById('ai-model-dialog');
let blocked = false;
let closeOnOutside = false;
const cancel = event => {event.preventDefault(); if (!blocked) dioxus.send('close');};
const backdrop = event => {
  if (blocked || !closeOnOutside || event.target !== dialog) return;
  const rect = dialog.getBoundingClientRect();
  if (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom) dioxus.send('close');
};
if (dialog) {
  dialog.addEventListener('cancel', cancel);
  dialog.addEventListener('click', backdrop);
  dialog.showModal();
  try {
    while (true) {
      const message = await dioxus.recv();
      if (message.stop) break;
      blocked = !!message.blocked;
      closeOnOutside = !!message.closeOnOutside;
    }
  } finally {
    dialog.removeEventListener('cancel', cancel);
    dialog.removeEventListener('click', backdrop);
    if (dialog.open) dialog.close();
  }
}
