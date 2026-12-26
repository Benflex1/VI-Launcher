// Texts that others wrote about their mods and releases. Lists hold them as one
// long line or as Markdown; these functions find what can be laid out in them.

const short = /(?:^|[\s(])(?:e\.g|i\.e|vs|etc|approx|incl|max|min|no|ver)\.$/i

/** Splits at `mark` where no bracket is open. */
function outside(text: string, mark: RegExp) {
  const parts: string[] = []
  let depth = 0
  let from = 0
  for (let at = 0; at < text.length; at++) {
    if ('([{'.includes(text[at])) depth++
    else if (')]}'.includes(text[at])) depth = Math.max(0, depth - 1)
    if (depth) continue
    mark.lastIndex = at
    const found = mark.exec(text)
    if (!found || short.test(text.slice(from, at + 1))) continue
    // What ends a sentence stays with it.
    parts.push(text.slice(from, at + (found[1]?.length ?? 0)))
    from = at + found[0].length
    at = from - 1
  }
  return [...parts, text.slice(from)].map(part => part.trim()).filter(Boolean)
}

/** Its sentences. "1.0.2.1" and "e.g. this" do not end one. */
export const sentences = (text: string) => outside(text, /([.!?]["'”’]?)\s+(?=["'“‘(]?[\p{Lu}\d<~])/uy)

/** Its paragraphs. One that would be a wall of text becomes several. */
export function paragraphs(text: string, long = 340) {
  return text.split(/\n\s*\n|\n/).map(part => part.trim()).filter(Boolean).flatMap(part => {
    if (part.length <= long) return [part]
    const all: string[] = []
    for (const sentence of sentences(part)) {
      const last = all[all.length - 1]
      if (last !== undefined && last.length + sentence.length < long) all[all.length - 1] = `${last} ${sentence}`
      else all.push(sentence)
    }
    return all
  })
}

/** The single statements of a text about keys: "F3 opens it; Esc goes back". */
export const statements = (text: string) => outside(text, /()(?:;|\s·)\s+/y).map(part => part.replace(/\.$/, ''))

const always = 'F(?:1[0-2]|[1-9])|Num(?:pad)? ?[0-9+*/-]|Page ?(?:Up|Down)|D-?[Pp]ad(?: ?(?:Left|Right|Up|Down)\\b)?|[LR][BT123]|Esc|Backspace|Ctrl|Alt|Shift'
const maybe = 'Insert|Enter|Escape|Tab|Space(?:bar)?|Home|End|Delete|Triangle|Square|Circle|Cross|Up|Down|(?:Left|Right)(?! (?:[Mm]ouse|[Ss]tick))|[A-Z]'
const key = new RegExp(`(?:${always}|${maybe})(?![\\p{L}\\p{N}_'’-])`, 'uy')
const sure = new RegExp(`^(?:${always})$`, 'u')
const some = new RegExp(`(?:^|[^\\p{L}\\p{N}])(?:${always})(?![\\p{L}\\p{N}_'’-])`, 'u')

/**
 * The text with the keys in it told apart. In a text `about` keys every word
 * that can be one is one. Elsewhere "Enter" and "A" only are after "press" and
 * in a chord, because they are words too, and a letter is one beside others.
 */
export function keyed(text: string, about = false) {
  const others = some.test(text)
  const parts: { text: string; key: boolean }[] = []
  const add = (text: string, key: boolean) => {
    const last = parts[parts.length - 1]
    if (last && !last.key && !key) last.text += text
    else parts.push({ text, key })
  }
  for (let at = 0; at < text.length;) {
    const before = text.slice(0, at)
    // The language.
    const language = /^C(?:\/C)?\+\+/.exec(text.slice(at))?.[0]
    if (language) {
      add(language, false)
      at += language.length
      continue
    }
    key.lastIndex = at
    const found = /[\p{L}\p{N}_'’-]$/u.test(before) ? null : key.exec(text)?.[0]
    const chord = found && (/\+ ?$/.test(before) || /^ ?\+ ?\S/.test(text.slice(at + found.length)))
    const told = found && /\b(?:press|presses|pressing|hold|holding|holds|tap|taps|key) $/i.test(before)
    // "A menu", and "I".
    const article = found === 'I' || found === 'A' && /(?:^|[.:;] |\w )$/.test(before) && /^ [a-z]/.test(text.slice(at + 1)) && !told
    if (found && !(article && !chord) && (sure.test(found) || about || chord || told || others && /^[B-HJ-Z]$/.test(found))) {
      add(found, true)
      at += found.length
    } else add(text[at++], false)
  }
  return parts
}

const named: Record<string, string> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: '\u00a0', copy: '©', reg: '®', trade: '™', hellip: '…', mdash: '—', ndash: '–', bull: '•', middot: '·', times: '×', rarr: '→', larr: '←' }
/** `&amp;` and the like as what they stand for. */
export const plain = (text: string) => text.replace(/&(?:#(\d{1,6})|#x([\da-f]{1,5})|([a-z]+));/gi, (all, number, hex, name) => {
  const code = number ? Number(number) : hex ? parseInt(hex, 16) : 0
  return name ? named[name.toLowerCase()] ?? all : code > 31 && code <= 0x10ffff ? String.fromCodePoint(code) : all
})
