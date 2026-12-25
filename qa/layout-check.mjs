#!/usr/bin/env node
// Headless Chromium layout regression for the VI Launcher header.
// Measures real bounding boxes at the required CSS widths and fails on:
//  - horizontal page overflow
//  - nav/right-cluster overlap
//  - nav items clipped outside the nav or under the window controls
//  - any page of the fixture nav being neither visible inline nor in the overflow menu
//  - a Play headline that is wider than its box. The headline is painted with
//    background-clip: text, so overflowing glyphs are not drawn at all.
//
// Uses the production built CSS and fonts via qa/layout-fixture.html
// (generated), served with dist/ from a loopback HTTP server: the built CSS
// refers to its fonts as /assets/..., which file:// URLs cannot resolve. No
// browser automation dependency: drives Chromium with --headless --dump-dom is
// insufficient for measurements, so we use the DevTools Protocol over a pipe
// via a tiny CDP client using the system chromium --remote-debugging-port.
//
// Run: node qa/layout-check.mjs
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync, readdirSync, existsSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, extname, join, normalize, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { tmpdir } from 'node:os'

const here = dirname(fileURLToPath(import.meta.url))
const root = resolve(here, '..')
const widths = [
  { w: 740, h: 600, label: 'minimum-window' },
  { w: 900, h: 700, label: '900' },
  { w: 1024, h: 720, label: '1024' },
  { w: 1150, h: 760, label: '1150' },
  { w: 1280, h: 800, label: '1280' },
  { w: 1440, h: 860, label: '1440' },
  { w: 1920, h: 1080, label: '1920' },
]

const css = readdirSync(join(root, 'dist/assets')).find(f => f.endsWith('.css'))
if (!css) { console.error('No built CSS found. Run npm run build first.'); process.exit(2) }

const template = readFileSync(join(here, 'layout-fixture.template.html'), 'utf8')
  .replace('../dist/assets/STYLESHEET', `/assets/${css}`)
const navItems = (template.match(/<nav id="nav"[\s\S]*?<\/nav>/)?.[0].match(/<button /g) ?? []).length

// Every headline src/components/play.tsx can show on the Play hero.
const headlines = ['Ready to play', 'Session active', 'Benchmark running', 'Stopping', 'Starting', 'Setting up', 'Preparing shaders',
  'Not set up yet', 'Ended with an error', 'Could not start', 'Runtime busy', 'Runtime changed', 'Game files missing',
  'Runtime unavailable', 'Not ready yet']
const fixturePath = join(here, 'layout-fixture.html')
writeFileSync(fixturePath, template)

const chromium = process.env.CHROMIUM || '/usr/bin/chromium'
const profile = join(tmpdir(), `vi-layout-${Date.now()}`)
mkdirSync(profile, { recursive: true })
const types = { '.css': 'text/css', '.html': 'text/html', '.woff2': 'font/woff2', '.woff': 'font/woff',
  '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp', '.jpg': 'image/jpeg' }
const dist = join(root, 'dist')
const server = createServer((req, res) => {
  const path = decodeURIComponent(new URL(req.url, 'http://localhost').pathname)
  const file = path === '/layout-fixture.html' ? fixturePath : normalize(join(dist, path))
  if ((file !== fixturePath && !file.startsWith(dist + sep)) || !existsSync(file)) {
    res.writeHead(404).end()
    return
  }
  res.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream' })
  res.end(readFileSync(file))
})
await new Promise(r => server.listen(0, '127.0.0.1', r))
const url = `http://127.0.0.1:${server.address().port}/layout-fixture.html`

// Port 0 lets Chromium pick a free port and announce it on stderr, so the
// check never guesses a port that another process already holds.
const chrome = spawn(chromium, [
  '--headless=new', '--remote-debugging-port=0',
  `--user-data-dir=${profile}`, '--no-sandbox', '--disable-gpu',
  '--hide-scrollbars', '--window-size=1440,900', 'about:blank',
], { stdio: ['ignore', 'pipe', 'pipe'] })
let chromeOutput = ''
let chromeExit = null
chrome.stdout.on('data', d => { chromeOutput += d })
chrome.stderr.on('data', d => { chromeOutput += d })
chrome.on('exit', (code, signal) => { chromeExit = signal ?? code })

const sleep = ms => new Promise(r => setTimeout(r, ms))

// A cold hosted runner can take well over ten seconds to start Chrome, so
// allow a minute, but stop at once if Chromium exits, and show its output.
async function getWsUrl() {
  const deadline = Date.now() + 60_000
  while (Date.now() < deadline) {
    if (chromeExit !== null) {
      throw new Error(`Chromium exited (${chromeExit}) before DevTools started:\n${chromeOutput}`)
    }
    const port = chromeOutput.match(/DevTools listening on ws:\/\/[^:]+:(\d+)\//)?.[1]
    if (port) {
      try {
        const res = await fetch(`http://127.0.0.1:${port}/json/list`)
        const tabs = await res.json()
        const page = tabs.find(t => t.type === 'page')
        if (page?.webSocketDebuggerUrl) return page.webSocketDebuggerUrl
      } catch { /* not ready yet */ }
    }
    await sleep(250)
  }
  chrome.kill('SIGKILL')
  throw new Error(`Chromium DevTools did not start within 60 s:\n${chromeOutput}`)
}

// Minimal WebSocket CDP client using the global WebSocket (Node 22+).
const wsUrl = await getWsUrl()
const ws = new WebSocket(wsUrl)
await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej })
let id = 0
const pending = new Map()
ws.onmessage = event => {
  const msg = JSON.parse(event.data)
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id)
    pending.delete(msg.id)
    msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result)
  }
}
function send(method, params = {}) {
  const mid = ++id
  return new Promise((resolve, reject) => {
    pending.set(mid, { resolve, reject })
    ws.send(JSON.stringify({ id: mid, method, params }))
  })
}

await send('Page.enable')
await send('Runtime.enable')
await send('Page.navigate', { url })
await sleep(1000)
await send('Runtime.evaluate', { expression: 'document.fonts && document.fonts.ready', awaitPromise: true })
{
  // Fail rather than measure fallback fonts.
  const { result } = await send('Runtime.evaluate', { returnByValue: true, awaitPromise: true,
    expression: `document.fonts.load('900 100px "Archivo Variable"').then(f => f.length)` })
  if (!result.value) { console.error('The display font did not load; measurements would be meaningless.'); process.exit(2) }
}

const results = []
let failures = 0

const measureExpr = `(() => {
  const q = s => document.querySelector(s);
  const rect = el => { const r = el.getBoundingClientRect(); return {x:r.x,y:r.y,w:r.width,h:r.height,right:r.right,bottom:r.bottom}; };
  const intersects = (a,b) => a.x < b.right - 0.5 && a.right > b.x + 0.5 && a.y < b.bottom - 0.5 && a.bottom > b.y + 0.5;
  const topbar = rect(q('#topbar'));
  const nav = rect(q('#nav'));
  const end = rect(q('.topbar-end'));
  const buttons = [...document.querySelectorAll('#nav > button')];
  const rects = buttons.map(b => ({ text: b.textContent.trim(), ...rect(b) }));
  const visible = rects.filter(b => b.w > 0 && b.h > 0);
  const labels = buttons.map(b => {
    const span = b.querySelector('span');
    const r = span ? span.getBoundingClientRect() : { width: 0, height: 0 };
    const style = getComputedStyle(span || b);
    return { text: b.textContent.trim(), w: r.width, h: r.height, clip: style.clipPath, position: style.position, fontSize: getComputedStyle(b).fontSize };
  });
  const labelsVisible = labels.filter(l => l.w > 1 && l.h > 1 && l.position !== 'absolute').length;
  const navEnds = buttons.map(b => ({ text: b.textContent.trim(), styles: getComputedStyle(b) }));
  const overlap = intersects(nav, end) || visible.some(b => intersects(b, end));
  const clipped = visible.some(b => b.right > nav.right + 1 || b.x < nav.x - 1 || b.y < topbar.y - 1 || b.bottom > topbar.bottom + 1);
  const singleRow = visible.every(b => Math.abs(b.y - visible[0].y) < 1 && Math.abs(b.h - visible[0].h) < 1);
  const docW = document.documentElement.scrollWidth;
  const winW = window.innerWidth;
  return { docW, winW, topbarH: topbar.h, nav, end, overlap, clipped, singleRow,
    count: buttons.length, visibleCount: visible.length, labelsVisible, labels,
    buttons: rects.map(b => ({ text: b.text, x: Math.round(b.x), right: Math.round(b.right), w: Math.round(b.w) })) };
})()`

const heroExpr = `(async () => {
  const h2 = document.querySelector('#hero-title');
  const content = document.querySelector('.hero-content').getBoundingClientRect();
  const out = [];
  for (const text of ${JSON.stringify(headlines)}) {
    h2.textContent = text;
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
    const box = h2.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(h2);
    const ink = [...range.getClientRects()];
    const inkRight = Math.max(...ink.map(r => r.right));
    const inkLeft = Math.min(...ink.map(r => r.left));
    const lines = new Set(ink.map(r => Math.round(r.top))).size;
    out.push({ text, fontSize: getComputedStyle(h2).fontSize, lines,
      overflow: Math.round(Math.max(inkRight - box.right, box.left - inkLeft, h2.scrollWidth - h2.clientWidth)),
      offscreen: Math.round(Math.max(box.right, inkRight) - window.innerWidth),
      contentRight: Math.round(content.right), mainRight: Math.round(document.querySelector('main').getBoundingClientRect().right) });
  }
  return out;
})()`

async function measureHero() {
  const { result } = await send('Runtime.evaluate', { returnByValue: true, awaitPromise: true, expression: heroExpr })
  return result.value
}

async function measure() {
  const { result } = await send('Runtime.evaluate', { returnByValue: true, expression: measureExpr })
  return result.value
}

for (const { w, h, label } of widths) {
  await send('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: false })
  await sleep(350)
  const first = await measure()
  await sleep(250)
  const second = await measure()
  const stable = JSON.stringify(first) === JSON.stringify(second)
  const m = second
  const problems = []
  if (m.docW > m.winW + 1) problems.push(`horizontal overflow ${m.docW} > ${m.winW}`)
  if (m.overlap) problems.push('nav overlaps right cluster')
  if (m.clipped) problems.push('nav item clipped outside nav/header')
  if (m.count !== navItems) problems.push(`expected ${navItems} nav buttons, got ${m.count}`)
  if (m.visibleCount !== navItems) problems.push(`only ${m.visibleCount}/${navItems} nav items visible`)
  if (m.labelsVisible !== navItems) problems.push(`only ${m.labelsVisible}/${navItems} nav labels visible`)
  const hero = await measureHero()
  const window_ = m.winW
  for (const line of hero) {
    if (line.overflow > 1) problems.push(`headline "${line.text}" overflows its box by ${line.overflow}px at ${line.fontSize}`)
    if (line.mainRight > window_ + 1) problems.push(`page content is ${line.mainRight - window_}px wider than the window`)
    if (line.offscreen > 0) problems.push(`headline "${line.text}" extends ${line.offscreen}px past the window`)
    if (line.lines > 2) problems.push(`headline "${line.text}" wraps to ${line.lines} lines`)
  }
  if (!m.singleRow) problems.push('nav is not a single row')
  if (!stable) problems.push('layout changed between measurements (oscillation)')
  const ok = problems.length === 0
  if (!ok) failures++
  results.push({ width: w, label, ...m, hero, stable, problems, ok })
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label.padEnd(16)} ${w}px  nav=${Math.round(m.nav.w)} end=${Math.round(m.end.w)} visible=${m.visibleCount} labels=${m.labelsVisible} font=${m.labels[0].fontSize} headline=${hero[0].fontSize} stable=${stable} docW=${m.docW}${problems.length ? '  -> ' + problems.join('; ') : ''}`)
}

await send('Emulation.clearDeviceMetricsOverride')
ws.close()
chrome.kill('SIGTERM')
server.close()
try { mkdirSync(join(here), { recursive: true }) } catch {}
writeFileSync(join(here, 'layout-results.json'), JSON.stringify(results, null, 2))
console.log(failures ? `\n${failures} width(s) failed` : '\nAll widths passed layout checks.')
process.exit(failures ? 1 : 0)
