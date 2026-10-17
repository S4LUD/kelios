// Follow the shipped stylesheet links in cascade order, not a duplicated list.
// Source guards still inspect the real rules after the CSS module extraction.
import {readFileSync} from 'node:fs';

export function readEditorCssSources() {
  const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
  const runtime = read('src/app/utils/runtime.rs');
  const assets = new Map([...runtime.matchAll(
    /static (EDITOR(?:_[A-Z]+)?_CSS): Asset = asset!\(\s*"\/([^"]+)",\s*AssetOptions::css\(\)\.with_static_head\(true\)/g,
  )].map(([, name, path]) => [name, path]));
  const links = [...runtime.matchAll(/link \{ rel: "stylesheet", href: (\w+) \}/g)]
    .map(([, name]) => name);
  const editorLinks = links.filter(name => /^EDITOR(?:_[A-Z]+)?_CSS$/.test(name));
  if (editorLinks.length !== assets.size || new Set(editorLinks).size !== assets.size
      || !assets.has('EDITOR_CSS') || editorLinks.some(name => !assets.has(name))) {
    throw new Error('Each startup editor stylesheet must be registered exactly once');
  }
  const start = links.indexOf('EDITOR_CSS');
  if (!/^RECORDER(?:_[A-Z_]+)?_CSS$/.test(links[start - 1] ?? '')
      || links[start + editorLinks.length] !== 'PROJECT_PICKER_CSS'
      || links.slice(start, start + editorLinks.length).some(name => !assets.has(name))) {
    throw new Error('Editor styles must remain contiguous between recorder and project styles');
  }
  const modules = editorLinks.map(name => assets.get(name)).filter(path => path.startsWith('assets/editor/'));
  const staticOrder = [...modules].sort();
  if (modules.some((path, index) => path !== staticOrder[index])) {
    throw new Error('Runtime CSS order must match the static-head path order');
  }
  return editorLinks.map(name => read(assets.get(name))).join('\n');
}
