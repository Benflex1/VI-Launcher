import { mockIPC } from '@tauri-apps/api/mocks'
import { createRoot } from 'react-dom/client'
import { loadLanguage, said, speak } from '@/lib/language'
import '@fontsource-variable/archivo/wdth.css'
import '@/index.css'
import { answers } from './answers'
import { cases } from './cases'
import { madeUp, plain, spelled } from './made-up'

// ?case=mods&language=de shows a page in a language. "made-up" is one nobody speaks.
const asked = new URLSearchParams(location.search)
const invented = asked.get('language') === 'made-up'
if (invented) speak('en-GB', madeUp)
else await loadLanguage(asked.get('language'))
const [{ App }, { headlines }] = await Promise.all([import('@/app'), import('@/components/play')])

/** What qa/layout-check.mjs reads. */
const demo = { cases: Object.keys(cases), headlines: Object.values(headlines), ready: false, problem: '', untranslated }
Object.assign(window, { demo })

const { [asked.get('case') ?? 'play']: chosen = {} } = cases
const replies: Record<string, unknown> = { ...answers, ...chosen.answers }
/** What was answered: names, paths and what somebody else wrote. */
const given = new Set<string>()
const noted = (reply: unknown) => {
  for (const [text] of JSON.stringify(reply ?? null).matchAll(/"(?:[^"\\]|\\.)*"/g)) for (const part of [JSON.parse(text), ...JSON.parse(text).split('/')]) given.add(part)
  return reply
}
mockIPC(async (command, payload) => {
  if (!(command in replies)) return null
  const reply = replies[command]
  try {
    return noted(typeof reply === 'function' ? await reply(payload) : reply)
  } catch (error) {
    throw noted(error)
  }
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
const named = (element: Element) => plain(element.getAttribute('aria-label') ?? element.textContent ?? '').trim()

export type Hand = typeof hand
/** Uses the page like a person would, with what is on the screen. */
const hand = {
  open: (page: string) => hand.press(page, 'nav button'),
  press: async (name: string, among = 'main :is(button, summary, label), .toast button') =>
    (await within(`"${name}"`, () => [...document.querySelectorAll<HTMLElement>(among)].find(element => shown(element) && named(element).startsWith(name)))).click(),
  type: async (name: string, text: string) => {
    const field = await within(`"${name}"`, () => [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('main :is(input, textarea)')]
      .find(field => plain(field.ariaLabel ?? '') === name || plain(field.labels?.[0]?.textContent ?? '').startsWith(name)))
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')?.set?.call(field, text)
    field.dispatchEvent(new Event('input', { bubbles: true }))
  },
  see: (text: string) => within(`"${text}"`, () => plain(document.body.innerText).includes(text)),
}

/** The texts of the launcher that are still English in the made-up language. */
function untranslated() {
  if (!invented) return []
  // Names, places and dates are the same in every language.
  const bare = (text: string) => text.replace(/Pierhead|FPS|[KMG]i?B|\d+ [A-Z][a-z]{2} \d{4}|\S*[\w-]+[./#][\w./#@-]+|\b[\da-f]{12,}\b/g, ' ')
  const names = [...given].flatMap(text => [text, bare(text)]).filter(text => text.trim().length > 1).sort((a, b) => b.length - a.length)
  const own = (text: string) => names.reduce((rest, name) => bare(rest.replaceAll(name, ' ')), text).replace(/\band\b/g, ' ')
  const walker = document.createTreeWalker(document.querySelector('dialog[open]') ?? document.body, NodeFilter.SHOW_TEXT)
  const texts = [...document.querySelectorAll('[aria-label], [title], [placeholder]')].flatMap(element => [element.getAttribute('aria-label'), element.getAttribute('title'), element.getAttribute('placeholder')])
  while (walker.nextNode()) if (!walker.currentNode.parentElement?.closest('script, style, code, .prose, .keys, .chords, .log')) texts.push(walker.currentNode.textContent)
  return [...new Set(texts.map(text => text?.trim() ?? ''))]
    .filter(text => !spelled(text) && (said(text) !== text || /[a-z][aeiou]|[aeiou][a-z]/i.test(own(text))))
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
