import { createElement, Fragment, type ReactNode } from 'react'

/**
 * The texts of the launcher. English is written where it is used, inside `t`,
 * `plural` or `rich`; `scripts/languages.mjs` collects it in
 * `src/languages/en.json`. A translation is a file beside that one with the
 * same keys. What it does not have stays English. See docs/TRANSLATING.md.
 */

/** A text, or its forms by number as `Intl.PluralRules` names them. */
export type Translation = string | Partial<Record<Intl.LDMLPluralRule, string>>
export type Language = {
  interface: Record<string, Translation>
  /** What the back end says. */
  messages?: Record<string, Translation>
}
type Values = Record<string, string | number | null | undefined>

/** The English file is only for translators: its texts are in the program. */
const files = import.meta.glob<Language>(['../languages/*.json', '!../languages/en.json'], { import: 'default' })
const codeOf = (path: string) => path.slice(path.lastIndexOf('/') + 1, -'.json'.length)

/** The languages there are, as codes such as `de` or `pt-BR`. */
export const languages = ['en', ...Object.keys(files).map(codeOf)].sort()

/** What a language calls itself, such as "Deutsch". */
export function nameOf(code: string) {
  const name = new Intl.DisplayNames([code], { type: 'language' }).of(code) ?? code
  return name.charAt(0).toLocaleUpperCase(code) + name.slice(1)
}

const SAVED = 'language'
let texts: Record<string, Translation> | null = null
let patterns: Pattern[] | null = null
let heard: Map<string, string> = new Map()

/** The language of the launcher. */
export let language = 'en'
/** For dates and numbers. The system's own way with English texts. */
export const locale = () => texts ? language : undefined

/** The language the user chose, or null for the one of the system. */
export function chosenLanguage(): string | null {
  try {
    return localStorage.getItem(SAVED)
  } catch {
    return null
  }
}

/** Takes effect when the window is loaded again: every text is made with it. */
export function chooseLanguage(code: string | null) {
  if (code) localStorage.setItem(SAVED, code)
  else localStorage.removeItem(SAVED)
  location.reload()
}

/** The first of the `wanted` languages that is there, also as a variant. */
export function fitting(wanted: readonly string[], there: readonly string[]) {
  for (const code of wanted) {
    const base = code.split('-')[0].toLowerCase()
    const found = there.find(one => one.toLowerCase() === code.toLowerCase())
      ?? there.find(one => one.toLowerCase() === base)
      ?? there.find(one => one.split('-')[0].toLowerCase() === base)
    if (found) return found
  }
  return 'en'
}

/** Speaks a language from now on. */
export function speak(code: string, translation: Language | null) {
  language = code
  texts = translation && { ...translation.messages, ...translation.interface }
  patterns = null
  heard = new Map()
}

/** Loads the language of the user. It must be there before the first text is made. */
export async function loadLanguage(chosen = chosenLanguage()) {
  const code = fitting(chosen ? [chosen] : navigator.languages, languages)
  document.documentElement.lang = code
  if (code === 'en') return
  try {
    speak(code, await files[`../languages/${code}.json`]())
  } catch {
    document.documentElement.lang = 'en'
  }
}

const fill = (text: string, values?: Values) =>
  values ? text.replace(/\{(\w+)\}/g, (all, name: string) => name in values ? String(values[name] ?? '') : all) : text

const translated = (text: string) => {
  const found = texts?.[text]
  return typeof found === 'string' && found ? found : text
}

/** A text in the language of the user, with `{name}` for what it is about. */
export const t = (text: string, values?: Values) => fill(translated(text), values)

/** A text about a number of things, which `{count}` stands for. */
export function plural(count: number, one: string, other: string, values?: Values) {
  const forms = texts?.[other]
  const form = typeof forms === 'object' ? forms[new Intl.PluralRules(language).select(count)] || forms.other : forms
  return fill(form || (count === 1 ? one : other), { count, ...values })
}

/** "One, two and three". */
export const listing = (items: string[]) => new Intl.ListFormat(locale() ?? 'en-GB').format(items)

/** A text with elements in it, such as a link or a name in bold. */
export const rich = (text: string, values: Record<string, ReactNode>) => createElement(Fragment, null,
  ...translated(text).split(/(\{\w+\})/).map(part => {
    const name = /^\{(\w+)\}$/.exec(part)?.[1]
    return name && name in values ? values[name] : part
  }))

type Pattern = { text: string; pattern: RegExp; names: string[] }

/** The messages with something in them, those with the most words first. One
 * with hardly a word of its own would be found in any other. */
const withValues = () => Object.keys(texts ?? {})
  .filter(text => /\{\w*\}/.test(text) && text.replace(/\{\w*\}|\P{L}/gu, '').length > 5)
  .map(text => {
    const names: string[] = []
    const pattern = text.split(/(\{\w*\})/).map(part => {
      const name = /^\{(\w*)\}$/.exec(part)
      if (!name) return part.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
      names.push(name[1])
      return '([^]+?)'
    }).join('')
    return { text, pattern: new RegExp(`^${pattern}$`), names }
  })
  .sort((a, b) => b.text.replace(/\{\w*\}/g, '').length - a.text.replace(/\{\w*\}/g, '').length)

/**
 * What the back end said, in the language of the user. It speaks English, so
 * the message is looked up as it is, and then among those that name something.
 */
export function said(text: string): string {
  if (!texts || !text) return text
  if (texts[text]) return translated(text)
  const known = heard.get(text)
  if (known !== undefined) return known
  heard.set(text, text)
  patterns ??= withValues()
  for (const { text: message, pattern, names } of patterns) {
    const found = pattern.exec(text)
    if (!found) continue
    let result = translated(message)
    names.forEach((name, at) => { result = result.replace(`{${name}}`, () => said(found[at + 1])) })
    heard.set(text, result)
    return result
  }
  // Two messages, one after the other.
  const sentences = text.split(/(?<=[.!?])\s+/)
  const result = sentences.length > 1 ? sentences.map(said).join(' ') : text
  heard.set(text, result)
  return result
}
