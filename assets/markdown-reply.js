let root;
let config;
let frame = 0;
const timers = new Set();
const pending = new Map();
let nextRequest = 0;
function handleLink(event) {
  const link = event.target.closest?.('a[href]');
  if (!link || !root.contains(link)) return;
  event.preventDefault(); event.stopPropagation();
  if (!event.isTrusted || (event.type === 'auxclick' && event.button !== 1)) return;
  const href = link.getAttribute('href');
  if (href.startsWith('#')) {
    root.querySelector(`#${CSS.escape(href.slice(1))}`)?.scrollIntoView({block:'nearest'});
  } else if (/^(https?:|mailto:)/i.test(href)) dioxus.send({kind:'link',url:href});
}
function enhance() {
  frame = 0;
  const next = document.getElementById(config.id);
  if (!next) return;
  if (root !== next) {
    root?.removeEventListener('click', handleLink);
    root?.removeEventListener('auxclick', handleLink);
    root = next;
    root.addEventListener('click', handleLink);
    root.addEventListener('auxclick', handleLink);
  }
  for (const pre of root.querySelectorAll('pre')) {
    if (pre.querySelector('.markdown-code-tools')) continue;
    const code = pre.querySelector('code');
    if (!code) continue;
    const tools = document.createElement('div'); tools.className = 'markdown-code-tools';
    const language = document.createElement('span');
    language.textContent = Array.from(code.classList).find(value => value.startsWith('language-'))?.slice(9) || 'Code';
    const copy = document.createElement('button'); copy.type = 'button'; copy.textContent = 'Copy';
    copy.setAttribute('aria-label','Copy code');
    copy.addEventListener('click',async event => {
      event.stopPropagation();
      try {await navigator.clipboard.writeText(code.textContent); copy.textContent = 'Copied';}
      catch {copy.textContent = 'Copy failed';}
      const timer = setTimeout(() => {copy.textContent='Copy';timers.delete(timer);},1500); timers.add(timer);
    });
    tools.append(language,copy); pre.prepend(tools);
  }
  for (const placeholder of root.querySelectorAll('span[data-kelios-image]')) {
    if (placeholder.firstChild) continue;
    const image = config.images[Number(placeholder.dataset.keliosImage)];
    if (!image) {placeholder.remove();continue;}
    const label = document.createElement('span'); label.textContent = image.alt || 'Image';
    const load = document.createElement('button'); load.type = 'button'; load.className = 'markdown-image-load';
    load.disabled = !image.url;
    load.textContent = image.url ? `Load image · ${new URL(image.url).hostname}` : 'Image URL blocked';
    load.addEventListener('click',event => {
      event.stopPropagation(); if (!event.isTrusted || !image.url) return;
      if (pending.size>=2) return;
      const request=nextRequest++;
      pending.set(request,{placeholder,load,image});
      load.disabled=true;load.textContent='Loading…';
      dioxus.send({kind:'image',url:image.url,request});
    });
    placeholder.append(label,load);
  }
}
try {
  while (true) {
    const message=await dioxus.recv();
    if (message.stop) break;
    if (message.image_result) {
      const result=message.image_result;
      const item=pending.get(result.request);pending.delete(result.request);
      if (!item || !item.placeholder.isConnected) continue;
      if (!result.data || !/^data:image\/(png|jpeg|gif|webp);base64,/.test(result.data)) {item.load.textContent=result.error || 'Image unavailable';continue;}
      const picture=document.createElement('img');picture.alt=item.image.alt;picture.title=item.image.title;picture.decoding='async';
      picture.addEventListener('error',()=>{item.load.textContent='Image unavailable';picture.remove();});
      picture.addEventListener('load',()=>item.load.remove());
      picture.src=result.data;item.placeholder.append(picture);
      continue;
    }
    config=message;
    pending.clear();
    if (!frame) frame=requestAnimationFrame(enhance);
  }
} finally {
  if (frame) cancelAnimationFrame(frame);
  for (const timer of timers) clearTimeout(timer);
  root?.removeEventListener('click',handleLink);
  root?.removeEventListener('auxclick',handleLink);
}
