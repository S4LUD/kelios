import assert from 'node:assert/strict'
import { after, test } from 'node:test'
import { readFileSync } from 'node:fs'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { createServer } from 'vite'

// Load through the real Vite/React transform without listening on a port,
// launching a browser, fetching imagery, or building the desktop app.
const vite = await createServer({ server: { middlewareMode: true }, appType: 'custom' })
after(async () => { await vite.close() })
const { default: App } = await vite.ssrLoadModule('/src/App.tsx')
const markup = renderToStaticMarkup(createElement(App))

test('all three showcase slots are completely empty', () => {
  const slots = [...markup.matchAll(/<div[^>]*class="showcase-surface [^"]+"[^>]*>(.*?)<\/div>/gs)]
  assert.equal(slots.length, 3)
  assert.ok(slots.every((slot) => slot[1] === ''))
})

test('opening background spans the page while hero content stays constrained', () => {
  assert.match(markup, /<section class="hero" id="top"[^>]*><div class="container hero-content">/)
  const css = readFileSync(new URL('../src/App.css', import.meta.url), 'utf8')
  const backdrop = css.match(/\.hero::before\s*\{([^}]+)\}/)?.[1]
  assert.ok(backdrop)
  assert.match(backdrop, /width: 100%;/)
  assert.match(backdrop, /left: 0;/)
  assert.doesNotMatch(backdrop, /100vw|min\(1000px|translateX/)
})

test('both Mac download buttons are disabled and labelled Coming soon', () => {
  const buttons = [...markup.matchAll(/<button[^>]*class="button button-mac"[^>]*>.*?<\/button>/gs)]
  assert.equal(buttons.length, 2)
  for (const [button] of buttons) {
    assert.match(button, /disabled/)
    assert.match(button, /macOS/)
    assert.match(button, /Coming soon/)
  }
})

test('Windows download links are configured and never empty', () => {
  const links = [...markup.matchAll(/<a class="button button-primary" href="([^"]+)"/g)]
  assert.equal(links.length, 2)
  for (const [, href] of links) assert.equal(new URL(href).protocol, 'https:')
})

test('homepage release version matches desktop manifests and package version', async () => {
  const { releaseVersion, latestReleaseUrl } = await vite.ssrLoadModule('/src/release.ts')
  const config = JSON.parse(readFileSync(new URL('../../src-tauri/tauri.conf.json', import.meta.url), 'utf8'))
  const pkg = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'))
  assert.equal(releaseVersion, config.version)
  assert.equal(releaseVersion, pkg.version)
  for (const path of ['../../Cargo.toml', '../../src-tauri/Cargo.toml']) {
    const manifest = readFileSync(new URL(path, import.meta.url), 'utf8')
    assert.equal(manifest.match(/^version = "([^"]+)"/m)?.[1], releaseVersion)
  }
  const lock = readFileSync(new URL('../../Cargo.lock', import.meta.url), 'utf8')
  for (const name of ['kelios', 'kelios-ui']) {
    assert.equal(lock.match(new RegExp(`name = "${name}"\\r?\\nversion = "([^"]+)"`))?.[1], releaseVersion)
  }
  assert.match(markup, new RegExp(`v${releaseVersion.replaceAll('.', '\\.')}`))
  assert.equal(latestReleaseUrl, 'https://github.com/S4LUD/kelios/releases/latest')
})

test('navigation anchors resolve to sections on this page', () => {
  const ids = new Set([...markup.matchAll(/\bid="([^"]+)"/g)].map((match) => match[1]))
  assert.equal([...markup.matchAll(/<h1\b/g)].length, 1)
  for (const [, target] of markup.matchAll(/href="#([^"]+)"/g)) assert.ok(ids.has(target), target)
  assert.match(markup, /Skip to content/)
  assert.match(markup, /aria-pressed="true"/)
})

test('selected features disclose workload, engine and platform limitations', () => {
  const requirements = markup.match(/<section[^>]*id="requirements"[\s\S]*?<\/section>/)?.[0]
  assert.ok(requirements)
  assert.equal([...requirements.matchAll(/class="requirement-row"/g)].length, 5)
  assert.match(requirements, /not every Kelios feature/)
  assert.match(requirements, /Resolution, frame rate, effects, and source codecs/)
  assert.match(requirements, /Imported videos do not contain that data/)
  assert.match(requirements, /Hair edges and fast movement/)
  assert.match(requirements, /Kokoro · English voiceover/)
  assert.match(requirements, /model alone is about 5 GB/)
  assert.match(requirements, /runs on CPU, not your GPU/)
  assert.match(requirements, /high memory use/)
  assert.match(requirements, /several minutes or longer/)
  assert.match(requirements, /not a promise of Mac feature parity/)
  assert.match(requirements, /without installing a voice engine/)
  assert.match(markup, /All features are available without a license/)
  assert.doesNotMatch(markup, /requires? Pro|Activate Pro/)
  assert.match(markup, /Internet access is needed for the download, then speech generation runs locally/)
  assert.doesNotMatch(requirements, /instant generation|guaranteed performance/i)
  assert.match(requirements, /do not promise real-time speech or a fixed completion time/)
  const css = readFileSync(new URL('../src/App.css', import.meta.url), 'utf8')
  assert.match(css, /\.requirement-row \{ grid-template-columns: 1fr;/)
})

test('three hardware profiles distinguish recommendations from measured minimums', () => {
  const cards = [...markup.matchAll(/<article class="hardware-profile">([\s\S]*?)<\/article>/g)].map((match) => match[1])
  assert.equal(cards.length, 3)
  for (const [index, name] of ['Kelios', 'Kokoro', 'VoxCPM2'].entries()) {
    assert.match(cards[index], new RegExp(`<h4>${name}</h4>`))
    for (const field of ['System', 'Processor', 'Memory', 'Graphics', 'Storage']) assert.ok(cards[index].includes(`<dt>${field}</dt>`))
  }
  assert.match(cards[0], /16 GB RAM/)
  assert.match(cards[0], /10 GB free/)
  assert.match(cards[1], /extra 5 GB/)
  assert.match(cards[1], /No dedicated GPU needed/)
  assert.match(cards[2], /32 GB RAM or more/)
  assert.match(cards[2], /Ryzen 7 5700G/)
  assert.match(cards[2], /extra 25 GB/)
  assert.match(cards[2], /CPU-only/)
  assert.match(markup, /not certified minimum requirements/)
  assert.match(markup, /11 GiB of physical memory and 16 GiB of committed memory/)
})

test('only the existing local brand mark is used as imagery', () => {
  const images = [...markup.matchAll(/<img[^>]*src="([^"]+)"/g)]
  assert.ok(images.length > 0)
  assert.ok(images.every(([, src]) => src === '/kelios.svg'))
  assert.doesNotMatch(markup, /vite\.svg|react\.svg|hero\.png|unsplash|placehold\.co/i)
  const css = ['src/index.css', 'src/App.css'].map((file) => readFileSync(new URL(`../${file}`, import.meta.url), 'utf8')).join('\n')
  assert.doesNotMatch(css, /@import|url\(/i)
  assert.match(css, /prefers-reduced-motion/)
  assert.match(css, /max-width: 640px/)
})
