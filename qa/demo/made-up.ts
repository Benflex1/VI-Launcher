import english from '@/languages/en.json'
import type { Language, Translation } from '@/lib/language'

/**
 * A language that nobody speaks: "Play" is "Plááy". It is as long as a real one
 * can be, and shows which texts nobody could translate.
 */
const accents: Record<string, string> = { a: 'á', e: 'é', i: 'í', o: 'ó', u: 'ú', A: 'Á', E: 'É', I: 'Í', O: 'Ó', U: 'Ú' }
const spell = (text: string) => text.replace(/\{\w+\}|[aeiou]/gi, part => accents[part]?.repeat(2) ?? part)
const all = (texts: Record<string, Translation>) => Object.fromEntries(Object.entries(texts).map(([text, value]): [string, Translation] =>
  [text, typeof value === 'string' ? spell(value) : { one: spell(value.one ?? ''), other: spell(value.other ?? '') }]))

export const madeUp: Language = { interface: all(english.interface), messages: all(english.messages) }
export const spelled = (text: string) => /([áéíóú])\1/i.test(text)
/** The English text again. */
export const plain = (text: string) => text.replace(/([áéíóú])\1/gi, (_, letter: string) => letter.normalize('NFD')[0])
