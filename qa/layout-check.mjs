#!/usr/bin/env node
// Headless Chromium layout regression for the VI Launcher header.
// Measures real bounding boxes at the required CSS widths and fails on:
//  - horizontal page overflow
//  - nav/right-cluster overlap
//  - nav items clipped outside the nav or under the window controls
//  - any of the 7 pages being neither visible inline nor in the overflow menu
//
// Uses the production built CSS via qa/layout-fixture.html (generated). No
// browser automation dependency: drives Chromium with --headless --dump-dom is
// insufficient for measurements, so we use the DevTools Protocol over a pipe
// via a tiny CDP client using the system chromium --remote-debugging-port.
//
// Run: node qa/layout-check.mjs
import { spawn } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync, readdirSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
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
  .replace('../dist/assets/STYLESHEET', `../dist/assets/${css}`)
const fixturePath = join(here, 'layout-fixture.html')
writeFileSync(fixturePath, template)

const chromium = process.env.CHROMIUM || '/usr/bin/chromium'
const profile = join(tmpdir(), `vi-layout-${Date.now()}`)
mkdirSync(profile, { recursive: true })
const port = 9333 + (Date.now() % 200)
const url = 'file://' + fixturePath

const chrome = spawn(chromium, [
  '--headless=new', `--remote-debugging-port=${port}`,
  `--user-data-dir=${profile}`, '--no-sandbox', '--disable-gpu',
  '--hide-scrollbars', '--window-size=1440,900', 'about:blank',
], { stdio: ['ignore', 'pipe', 'pipe'] })

const sleep = ms => new Promise(r => setTimeout(r, ms))

async function getWsUrl() {
  for (let i = 0; i < 40; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/list`)
      const tabs = await res.json()
      const page = tabs.find(t => t.type === 'page')
      if (page?.webSocketDebuggerUrl) return page.webSocketDebuggerUrl
    } catch { /* not up yet */ }
    await sleep(250)
  }
  throw new Error('Chromium DevTools did not start')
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
  if (m.count !== 7) problems.push(`expected 7 nav buttons, got ${m.count}`)
  if (m.visibleCount !== 7) problems.push(`only ${m.visibleCount}/7 nav items visible`)
  if (m.labelsVisible !== 7) problems.push(`only ${m.labelsVisible}/7 nav labels visible`)
  if (!m.singleRow) problems.push('nav is not a single row')
  if (!stable) problems.push('layout changed between measurements (oscillation)')
  const ok = problems.length === 0
  if (!ok) failures++
  results.push({ width: w, label, ...m, stable, problems, ok })
  console.log(`${ok ? 'PASS' : 'FAIL'}  ${label.padEnd(16)} ${w}px  nav=${Math.round(m.nav.w)} end=${Math.round(m.end.w)} visible=${m.visibleCount} labels=${m.labelsVisible} font=${m.labels[0].fontSize} stable=${stable} docW=${m.docW}${problems.length ? '  -> ' + problems.join('; ') : ''}`)
}

await send('Emulation.clearDeviceMetricsOverride')
ws.close()
chrome.kill('SIGTERM')
try { mkdirSync(join(here), { recursive: true }) } catch {}
writeFileSync(join(here, 'layout-results.json'), JSON.stringify(results, null, 2))
console.log(failures ? `\n${failures} width(s) failed` : '\nAll widths passed layout checks.')
process.exit(failures ? 1 : 0)
