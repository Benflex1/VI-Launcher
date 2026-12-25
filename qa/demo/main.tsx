import { mockIPC } from '@tauri-apps/api/mocks'
import { createRoot } from 'react-dom/client'
import { App } from '@/app'
import { headlines } from '@/components/play'
import '@fontsource-variable/archivo/wdth.css'
import '@/index.css'
import { answers } from './answers'
import { cases } from './cases'

/** What qa/layout-check.mjs reads. */
const demo = { cases: Object.keys(cases), headlines: Object.values(headlines), ready: false, problem: '' }
Object.assign(window, { demo })

const { [new URLSearchParams(location.search).get('case') ?? 'play']: chosen = {} } = cases
const replies: Record<string, unknown> = { ...answers, ...chosen.answers }
mockIPC((command, payload) => {
  if (!(command in replies)) return null
  const reply = replies[command]
  return typeof reply === 'function' ? reply(payload) : reply
})

const within = async <T,>(what: string, look: () => T | undefined | null) => {
  for (const end = Date.now() + 5000; Date.now() < end;) {
    const found = look()
    if (found) return found
    await new Promise(done => setTimeout(done, 15))
  }
  throw new Error(`${what} did not appear`)
}
const shown = (element: Element) => element.getClientRects().length > 0
const named = (element: Element) => (element.getAttribute('aria-label') ?? element.textContent ?? '').trim()

export type Hand = typeof hand
/** Uses the page like a person would, with what is on the screen. */
const hand = {
  open: (page: string) => hand.press(page, 'nav button'),
  press: async (name: string, among = 'main :is(button, summary, label), .toast button') =>
    (await within(`"${name}"`, () => [...document.querySelectorAll<HTMLElement>(among)].find(element => shown(element) && named(element).startsWith(name)))).click(),
  type: async (name: string, text: string) => {
    const field = await within(`"${name}"`, () => [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('main :is(input, textarea)')]
      .find(field => field.ariaLabel === name || field.labels?.[0]?.textContent?.startsWith(name)))
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')?.set?.call(field, text)
    field.dispatchEvent(new Event('input', { bubbles: true }))
  },
  see: (text: string) => within(`"${text}"`, () => document.body.innerText.includes(text)),
}

createRoot(document.getElementById('root')!).render(<App />)

try {
  await within('The launcher', () => document.querySelector('main h1'))
  await chosen.show?.(hand)
  await document.fonts.ready
  // Lists and pictures that were asked for meanwhile.
  await new Promise(done => setTimeout(done, 60))
} catch (error) {
  demo.problem = String(error)
}
demo.ready = true
