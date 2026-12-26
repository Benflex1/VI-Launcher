#!/usr/bin/env node
// Shows every page of the launcher in every state of qa/demo/cases.ts in a real
// browser, at seven window sizes, and measures what a person would stumble over:
//  - something is wider than its place, or text is cut off or sticks out
//  - texts or controls lie on top of each other
//  - text has too little contrast
//  - a control is too small, has no name, cannot be reached with Tab, or does
//    not show that it has the focus
//  - the directions of a controller do not lead to a control
//  - a text does not reach a screen reader
//  - a headline of Play does not fit
//
//   npm run test:layout                          everything
//   npm run test:layout -- --only play,mods      only cases that start like this
//   npm run test:layout -- --pictures <folder>   also saves a picture of each
//   npm run test:layout -- --made-up             in a language that nobody speaks, whose
//                                                words are longer: also finds texts that
//                                                cannot be translated
//
// It builds the real pages with made-up answers (qa/demo) and drives Chromium
// over the DevTools protocol, so it needs no browser automation package.
// CHROMIUM names another browser.
import { spawn } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs'
import { createServer } from 'node:http'
import { availableParallelism, tmpdir } from 'node:os'
import { extname, join, normalize, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { build } from 'vite'

const { values: options } = parseArgs({ options: { only: { type: 'string', default: '' }, pictures: { type: 'string' }, 'made-up': { type: 'boolean', default: false } } })
const sizes = [[640, 440], [740, 580], [900, 700], [1024, 720], [1360, 900], [1920, 1080], [1056, 660]]
/** The whole screen of a Steam Deck, where everything is a little larger. */
const handheld = sizes[6]
const work = mkdtempSync(join(tmpdir(), 'vi-layout-'))
const site = join(work, 'site')
const sleep = ms => new Promise(done => setTimeout(done, ms))

await build({ configFile: fileURLToPath(new URL('demo/vite.config.ts', import.meta.url)), logLevel: 'warn', build: { outDir: site, emptyOutDir: true, chunkSizeWarningLimit: 2000 } })

const types = { '.css': 'text/css', '.html': 'text/html', '.woff2': 'font/woff2', '.js': 'text/javascript', '.svg': 'image/svg+xml', '.png': 'image/png', '.webp': 'image/webp' }
const server = createServer((request, response) => {
  const path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname)
  const file = normalize(join(site, path === '/' ? 'index.html' : path))
  if (!file.startsWith(site + sep) || !existsSync(file)) return void response.writeHead(404).end()
  // Every state is a fresh page, but the program and the pictures stay the same:
  // the browser keeps them, and the program does not have to be compiled again.
  response.writeHead(200, { 'content-type': types[extname(file)] ?? 'application/octet-stream', 'cache-control': 'max-age=3600' }).end(readFileSync(file))
})
await new Promise(done => server.listen(0, '127.0.0.1', done))
const address = `http://127.0.0.1:${server.address().port}/`

// Port 0 lets Chromium pick a free port and announce it on stderr.
const chromium = spawn(process.env.CHROMIUM || '/usr/bin/chromium', [
  '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${join(work, 'profile')}`, '--no-sandbox', '--disable-gpu',
  // Nothing goes back to a page that was measured, so none is kept in memory.
  '--disable-back-forward-cache',
  // A window behind another one is drawn too: its picture is measured.
  '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', 'about:blank',
], { stdio: ['ignore', 'ignore', 'pipe'] })
let output = ''
let exited = null
chromium.stderr.on('data', data => { output += data })
chromium.on('error', error => { exited = error.message })
chromium.on('exit', (code, signal) => { exited = signal ?? code })

/** A cold hosted runner can take well over ten seconds to start the browser. */
async function browserAddress() {
  for (const end = Date.now() + 60_000; Date.now() < end; await sleep(100)) {
    if (exited !== null) throw new Error(`Chromium ended (${exited}) before it could be used:\n${output}`)
    const found = output.match(/DevTools listening on (ws:\S+)/)?.[1]
    if (found) return found
  }
  throw new Error(`Chromium did not start within 60 s:\n${output}`)
}

/** One connection for all tabs: every message names the tab's session. */
async function connect() {
  const socket = new WebSocket(await browserAddress())
  await new Promise((done, failed) => { socket.onopen = done; socket.onerror = failed })
  let last = 0
  const waiting = new Map()
  socket.onmessage = ({ data }) => {
    const { id, result, error } = JSON.parse(data)
    const call = waiting.get(id)
    if (!call) return
    waiting.delete(id)
    if (error) call.failed(new Error(`${call.method}: ${error.message}`))
    else call.done(result)
  }
  return sessionId => (method, params = {}) => new Promise((done, failed) => {
    const call = ++last
    // Nothing here takes long, so a call without an answer is a problem of its own.
    const late = setTimeout(() => { waiting.delete(call); failed(new Error(`${method} got no answer: ${JSON.stringify(params).slice(0, 80)}`)) }, 20_000)
    const settle = then => value => { clearTimeout(late); then(value) }
    waiting.set(call, { done: settle(done), failed: settle(failed), method })
    socket.send(JSON.stringify({ id: call, method, params, sessionId }))
  })
}

/** Runs in the page. Returns what is wrong with it. `behind` is a picture of
 * the page without its texts: they can lie on a photograph. */
async function inspect(behind, longer) {
  const problems = new Set()
  const describe = element => {
    const name = (element.getAttribute('aria-label') ?? element.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 48)
    return `<${element.tagName.toLowerCase()}${element.classList.length ? `.${[...element.classList].join('.')}` : ''}> "${name}"`
  }
  // Elements that scroll sideways on purpose.
  const sideways = '.log, .compare'
  const dialog = document.querySelector('dialog[open]')
  const root = dialog ?? document.body
  const hidden = element => element.closest('.sr-only') || !element.checkVisibility({ visibilityProperty: true }) || getComputedStyle(element).clipPath === 'inset(50%)'

  if (document.documentElement.scrollWidth > innerWidth) problems.add(`The window scrolls sideways by ${document.documentElement.scrollWidth - innerWidth} px`)
  for (const element of root.querySelectorAll('*')) {
    if (element.scrollWidth > element.clientWidth + 1 && ['auto', 'scroll'].includes(getComputedStyle(element).overflowX) && !element.matches(sideways) && !hidden(element)) {
      problems.add(`Scrolls sideways by ${element.scrollWidth - element.clientWidth} px: ${describe(element).slice(0, 80)}`)
    }
  }

  /** The part of the window in which an element can be seen. Without `now`, also what scrolling down brings into sight. */
  const frame = (element, now) => {
    const box = { left: 0, right: innerWidth, top: 0, bottom: innerHeight }
    for (let parent = element, scrolls = false; parent; parent = parent.parentElement) {
      const { overflowX, overflowY } = getComputedStyle(parent)
      if (overflowX === 'visible') continue
      const { left, right, top, bottom } = parent.getBoundingClientRect()
      box.left = Math.max(box.left, left); box.right = Math.min(box.right, right)
      scrolls ||= !now && ['auto', 'scroll'].includes(overflowY)
      if (scrolls) { box.top = -Infinity; box.bottom = Infinity }
      else { box.top = Math.max(box.top, top); box.bottom = Math.min(box.bottom, bottom) }
      // It lies over the page, whose edges do not cut it off.
      if (parent.matches('dialog, .popup')) break
    }
    return box
  }

  const texts = []
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  while (walker.nextNode()) {
    const node = walker.currentNode
    const element = node.parentElement
    if (!node.data.trim() || !element || element.closest('script, style, .log') || hidden(element)) continue
    const range = document.createRange()
    range.selectNodeContents(node)
    const box = frame(element, false)
    for (const rect of range.getClientRects()) {
      if (rect.width < 1) continue
      // The lines after the last one of a text that is shortened on purpose.
      if (getComputedStyle(element).webkitLineClamp !== 'none' && rect.top > element.getBoundingClientRect().bottom - 2) continue
      texts.push({ element, rect })
      if (element.closest(sideways)) continue
      // Longer words may end in dots where the whole text is one click away.
      if (longer && getComputedStyle(element).textOverflow === 'ellipsis') continue
      // A row of a list that is squeezed: its text goes on in the next one.
      const own = element.closest('button, summary')?.getBoundingClientRect()
      if (own && (rect.bottom > own.bottom + 1 || rect.top < own.top - 1)) problems.add(`Higher than its button: ${describe(element)}`)
      if (rect.right > box.right + 1 || rect.left < box.left - 1 || rect.bottom > box.bottom + 2 || rect.top < box.top - 2) problems.add(`Cut off: ${describe(element)}`)
    }
  }
  // WebKitGTK leaves out the text of a span that is laid out as a block, also
  // by a flex or grid around it, unless what is around it reads its text itself.
  const reads = 'p, li, h1, h2, h3, button, a, label, summary, td, th, pre, strong, small, [role]:not([role="group"], [role="status"], [role="alert"])'
  for (const { element } of texts) {
    let part = element
    let block = false
    while (part.tagName === 'SPAN' && !part.matches(reads)) {
      block ||= !getComputedStyle(part).display.startsWith('inline')
      part = part.parentElement
    }
    if (block && !part.matches(`span, ${reads}`) && !element.closest('[aria-hidden="true"]')) problems.add(`Screen readers do not get: ${describe(element)}`)
  }
  const over = (a, b, high = 1) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > high
  /** What is over the page hides it on purpose. */
  const layer = element => element.closest('.toast, .popup, dialog') ?? null
  /** What there is to see of a text now, and nothing if it is under a menu. */
  const menu = root.querySelector('.popup')
  const seen = texts.map(({ element, rect }) => {
    const box = frame(element, true)
    const part = { left: Math.max(rect.left, box.left), right: Math.min(rect.right, box.right), top: Math.max(rect.top, box.top), bottom: Math.min(rect.bottom, box.bottom) }
    return { element, rect: part, covered: Boolean(menu && !menu.contains(element) && over(part, menu.getBoundingClientRect(), 0)) }
  })
  seen.forEach((a, index) => {
    for (const b of seen.slice(index + 1)) {
      // A line box is higher than its letters.
      if (a.element !== b.element && layer(a.element) === layer(b.element) && over(a.rect, b.rect, 5)) problems.add(`Texts on top of each other: ${describe(a.element)} and ${describe(b.element)}`)
    }
  })

  const controls = [...root.querySelectorAll('button, a[href], input, summary')].filter(element => !hidden(element))
  controls.forEach((control, index) => {
    const target = control.closest('label') ?? control
    const rect = target.getBoundingClientRect()
    const inText = control.tagName === 'A' || control.matches('.link')
    if (!inText && (rect.width < 24 || rect.height < 24)) problems.add(`Too small (${Math.round(rect.width)} × ${Math.round(rect.height)}): ${describe(control)}`)
    for (const other of controls.slice(index + 1)) {
      if (!control.contains(other) && layer(control) === layer(other) && over(control.getBoundingClientRect(), other.getBoundingClientRect())) {
        const [a, b] = [frame(control, true), frame(other, true)]
        // One of them may be scrolled out of sight under the other.
        const seen = { left: Math.max(a.left, b.left), right: Math.min(a.right, b.right), top: Math.max(a.top, b.top), bottom: Math.min(a.bottom, b.bottom) }
        const both = { left: Math.max(rect.left, other.getBoundingClientRect().left), right: Math.min(rect.right, other.getBoundingClientRect().right), top: Math.max(rect.top, other.getBoundingClientRect().top), bottom: Math.min(rect.bottom, other.getBoundingClientRect().bottom) }
        if (over(seen, both)) problems.add(`Controls on top of each other: ${describe(control)} and ${describe(other)}`)
      }
    }
  })

  const parse = color => (color.match(/[\d.]+/g) ?? []).map(Number)
  const linear = Array.from({ length: 256 }, (_, value) => value / 255 <= .04045 ? value / 255 / 12.92 : ((value / 255 + .055) / 1.055) ** 2.4)
  const light = ([red, green, blue]) => .2126 * linear[Math.round(red)] + .7152 * linear[Math.round(green)] + .0722 * linear[Math.round(blue)]
  const image = new Image()
  image.src = `data:image/png;base64,${behind}`
  await image.decode()
  const canvas = document.createElement('canvas')
  canvas.width = innerWidth; canvas.height = innerHeight
  const pixels = canvas.getContext('2d', { willReadFrequently: true })
  pixels.drawImage(image, 0, 0)
  for (const { element, rect, covered } of seen) {
    // The mark is painted with a gradient; a disabled control may be faint.
    if (covered || element.closest('.brand, :disabled, label:has(:disabled)')) continue
    const [left, top, right, bottom] = [rect.left, rect.top, rect.right, rect.bottom].map(Math.round)
    // What is scrolled out of sight is seen in another state or size.
    if (right - left < 2 || bottom - top < 2) continue
    const { data } = pixels.getImageData(left, top, right - left, bottom - top)
    const style = getComputedStyle(element)
    const front = light(parse(style.color))
    const contrasts = []
    // Every third pixel both ways is enough to find what is bright.
    for (let y = 0; y < bottom - top; y += 3) {
      for (let x = 0; x < right - left; x += 3) {
        const at = 4 * (y * (right - left) + x)
        const back = .2126 * linear[data[at]] + .7152 * linear[data[at + 1]] + .0722 * linear[data[at + 2]]
        contrasts.push((Math.max(front, back) + .05) / (Math.min(front, back) + .05))
      }
    }
    // A single bright pixel does not hide a letter; one in twenty does.
    const contrast = contrasts.sort((a, b) => a - b)[Math.floor(contrasts.length / 20)]
    const size = parseFloat(style.fontSize)
    const large = size >= 24 || (size >= 18.66 && Number(style.fontWeight) >= 700)
    if (contrast < (large ? 3 : 4.5)) problems.add(`Contrast ${contrast.toFixed(1)}: ${describe(element)}`)
  }
  return [...problems]
}

/** Runs in the page after each press of Tab. */
function focused() {
  const element = document.activeElement
  if (!element || element === document.body) return null
  const all = window.reached ??= new Set()
  const again = all.has(element)
  all.add(element)
  const shows = [element, element.closest('label')].some(part => part && getComputedStyle(part).outlineStyle !== 'none' && parseFloat(getComputedStyle(part).outlineWidth) >= 2)
  // The first line of a link that has more than one.
  const [rect] = element.getClientRects()
  const on = document.elementFromPoint(rect.left + rect.width / 2, rect.top + Math.min(rect.height / 2, 20))
  const covered = !on || !(element.contains(on) || on.contains(element) || on.closest('label')?.contains(element))
  const name = `"${(element.getAttribute('aria-label') ?? element.textContent ?? '').trim().slice(0, 48)}"`
  return { again, problem: !shows ? `The focus does not show on ${name}` : covered ? `The focus is out of sight on ${name}` : null }
}
/** Runs in the page: which controls Tab did not reach. */
function missed() {
  const root = document.querySelector('dialog[open]') ?? document
  return [...root.querySelectorAll('button, a[href], input, summary')].filter(element => element.checkVisibility({ visibilityProperty: true }) && !element.disabled && !window.reached?.has(element))
    .map(element => `Tab does not reach "${(element.getAttribute('aria-label') ?? element.textContent ?? '').trim().slice(0, 48)}"`)
}
/** Runs in the page: whether every headline fits, however long the state's name is. */
function headlines(longer) {
  const element = document.querySelector('.headline')
  return window.demo.headlines.flatMap(text => {
    element.textContent = text
    const range = document.createRange()
    range.selectNodeContents(element)
    const lines = [...range.getClientRects()]
    const out = Math.max(...lines.map(line => line.right)) - element.getBoundingClientRect().right
    return out > 1 ? [`The headline "${text}" is ${Math.round(out)} px too wide`] : lines.length > (longer ? 3 : 2) ? [`The headline "${text}" takes ${lines.length} lines`] : []
  })
}

let failed = 0
try {
  const session = await connect()
  const browser = session(undefined)
  const open = async () => {
    const { targetId } = await browser('Target.createTarget', { url: 'about:blank', newWindow: true })
    const { sessionId } = await browser('Target.attachToTarget', { targetId, flatten: true })
    const tab = session(sessionId)
    const run = async (work, ...given) => {
      const { result, exceptionDetails } = await tab('Runtime.evaluate', { expression: `(${work})(${given.map(value => JSON.stringify(value)).join()})`, returnByValue: true, awaitPromise: true })
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
      return result.value
    }
    await tab('Page.enable')
    await tab('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] })
    await tab('Emulation.setLocaleOverride', { locale: 'en-GB' })
    await tab('Emulation.setTimezoneOverride', { timezoneId: 'UTC' })
    // Every tab believes to be in front, so all of them have the focus.
    await tab('Emulation.setFocusEmulationEnabled', { enabled: true })
    const visit = async (name, [width, height]) => {
      await tab('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
      await tab('Page.navigate', { url: `${address}?case=${name}${options['made-up'] ? '&language=made-up' : ''}${width === handheld[0] ? '&handheld' : ''}` })
      for (const end = Date.now() + 20_000; !(await run(() => window.demo?.ready).catch(() => false)); await sleep(20)) {
        if (Date.now() > end) throw new Error('The page did not get ready')
      }
    }
    return { tab, run, visit }
  }

  const first = await open()
  await first.visit('play', sizes[4])
  const names = (await first.run(() => window.demo.cases)).filter(name => options.only.split(',').some(start => name.startsWith(start)))
  const fonts = await first.run(() => document.fonts.load('900 20px "Archivo Variable"').then(found => found.length))
  if (!fonts) throw new Error('The typeface did not load, so nothing could be measured.')
  if (options.pictures) mkdirSync(options.pictures, { recursive: true })

  const views = names.flatMap(name => sizes.map(size => ({ name, size, problems: [] })))
  const waiting = [...views]
  const worker = async ({ tab, run, visit }) => {
    for (let view = waiting.shift(), count = 1; view; view = waiting.shift(), count++) {
      const { name, size, problems } = view
      try {
        // The pictures of the pages before this one add up to gigabytes until
        // the browser tidies up by itself.
        if (count % 4 === 0) await tab('HeapProfiler.collectGarbage')
        await visit(name, size)
        const problem = await run(() => window.demo.problem)
        if (problem) problems.push(problem)
        for (const text of await run(() => window.demo.untranslated())) problems.push(`Cannot be translated: "${text}"`)
        await run(() => { document.head.insertAdjacentHTML('beforeend', '<style id="textless">*, *::placeholder { color: transparent !important; -webkit-text-fill-color: transparent !important; transition: none !important } svg { visibility: hidden !important }</style>') })
        const textless = await tab('Page.captureScreenshot', { format: 'png', optimizeForSpeed: true })
        await run(() => document.querySelector('#textless').remove())
        problems.push(...await run(inspect, textless.data, options['made-up']))
        if (options.pictures) {
          const { data } = await tab('Page.captureScreenshot', { format: 'png', optimizeForSpeed: true })
          writeFileSync(join(options.pictures, `${name}-${size[0]}.png`), Buffer.from(data, 'base64'))
        }
        const { nodes } = await tab('Accessibility.getFullAXTree')
        for (const { ignored, role, name } of nodes) {
          if (!ignored && ['button', 'link', 'combobox', 'checkbox', 'textbox', 'dialog', 'alertdialog'].includes(role?.value) && !name?.value) problems.push(`A ${role.value} has no name`)
        }
        if (name === 'play') problems.push(...await run(headlines, options['made-up']))
        // Tab goes the same way at every size, except where a page turns into one column.
        if (size === sizes[0] || size === sizes[4]) {
          // A dialog opens with the focus on its first control. Tab comes back to it only by way of
          // the browser's own controls, and a moment late.
          await run(() => { if (document.activeElement.tabIndex >= 0) window.reached = new Set([document.activeElement]) })
          for (let presses = 0; presses < 250; presses++) {
            await tab('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 })
            await tab('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 })
            const now = await run(focused)
            if (!now) continue
            if (now.problem) problems.push(now.problem)
            if (now.again) break
          }
          problems.push(...await run(missed))
        }
        if ([sizes[0], sizes[4], handheld].includes(size)) problems.push(...(await run(() => window.demo.outOfReach())).map(name => `A controller does not reach "${name.slice(0, 48)}"`))
      } catch (error) {
        problems.push(String(error))
      }
    }
  }
  const others = await Promise.all(Array.from({ length: Math.min(7, Math.max(1, availableParallelism() - 2)) }, open))
  await Promise.all([first, ...others].map(worker))

  for (const name of names) {
    const found = new Map()
    for (const { size, problems } of views.filter(view => view.name === name)) {
      for (const problem of new Set(problems)) found.set(problem, [...found.get(problem) ?? [], size[0]])
    }
    console.log(`${found.size ? 'FAIL' : 'ok  '} ${name}`)
    for (const [problem, widths] of found) console.log(`       ${widths.join(', ')}: ${problem}`)
    if (found.size) failed++
  }
  console.log(failed ? `\n${failed} of ${names.length} states have problems.` : `\nAll ${names.length} states are fine at ${sizes.map(size => size[0]).join(', ')} px.`)
} finally {
  chromium.kill()
  server.close()
  await sleep(200)
  rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
}
process.exit(failed ? 1 : 0)
