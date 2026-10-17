// Follow shipped startup links so source guards inspect the extracted rules.
import {readFileSync} from 'node:fs';

export function readRecorderCssSources() {
  const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
  const runtime = read('src/app/utils/runtime.rs');
  const assets = new Map([...runtime.matchAll(
    /static (RECORDER(?:_[A-Z_]+)?_CSS): Asset = asset!\(\s*"\/([^"]+)",\s*AssetOptions::css\(\)\.with_static_head\(true\)/g,
  )].map(([, name, path]) => [name, path]));
  const links = [...runtime.matchAll(/link \{ rel: "stylesheet", href: (\w+) \}/g)]
    .map(([, name]) => name);
  const start = links.indexOf('RECORDER_CSS');
  const recorderLinks = links.filter(name => /^RECORDER(?:_[A-Z_]+)?_CSS$/.test(name));
  if (!assets.has('RECORDER_CSS')
      || JSON.stringify(recorderLinks) !== JSON.stringify([...assets.keys()])
      || JSON.stringify(links.slice(start - 1, start + assets.size + 1))
        !== JSON.stringify(['BASE_CSS', ...assets.keys(), 'EDITOR_CSS'])) {
    throw new Error('Each startup recorder stylesheet must be linked once in registered cascade order');
  }
  const modules = [...assets.values()].filter(path => path.startsWith('assets/recorder/'));
  if (JSON.stringify(modules) !== JSON.stringify([...modules].sort())) {
    throw new Error('Recorder runtime CSS order must match static-head path order');
  }
  return recorderLinks.map(name => read(assets.get(name))).join('\n');
}
