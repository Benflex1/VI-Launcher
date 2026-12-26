#!/usr/bin/env node
// The texts of the launcher for translators. See docs/TRANSLATING.md.
//
//   node scripts/languages.mjs write   collects every text in src/languages/en.json
//                                      and gives the other languages the new ones
//   node scripts/languages.mjs check   fails when that was forgotten, or when a
//                                      translation does not fit its text
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import ts from 'typescript'

const root = join(import.meta.dirname, '..')
const folder = join(root, 'src/languages')
const problems = []

// ───────── The pages ─────────

/** Every text in `t`, `plural` and `rich`, in the order of the pages. */
function interfaceTexts() {
  const files = readdirSync(join(root, 'src'), { recursive: true })
    .filter(file => /\.tsx?$/.test(file) && !/\.test\.|^test\/|language\.ts$/.test(file))
  const pages = ['app', 'onboarding', 'play', 'graphics', 'runtimes', 'runtime', 'mods', 'mod', 'saves', 'updates', 'settings', 'diagnostics']
  const place = file => { const at = pages.findIndex(page => file.split('/').pop().startsWith(page)); return at < 0 ? pages.length : at }
  const texts = {}
  for (const file of files.sort((a, b) => place(a) - place(b) || a.localeCompare(b))) {
    const source = ts.createSourceFile(file, readFileSync(join(root, 'src', file), 'utf8'), ts.ScriptTarget.Latest, true, file.endsWith('x') ? ts.ScriptKind.TSX : ts.ScriptKind.TS)
    const literal = (node, call) => {
      if (node && ts.isStringLiteralLike(node)) return node.text
      const { line } = source.getLineAndCharacterOfPosition(call.getStart())
      problems.push(`src/${file}:${line + 1}: write the text out in ${call.expression.text}(), so that it can be collected`)
      return ''
    }
    const visit = node => {
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
        const name = node.expression.text
        if (name === 't' || name === 'rich') {
          const text = literal(node.arguments[0], node)
          texts[text] ??= text
        } else if (name === 'plural') {
          const [one, other] = [literal(node.arguments[1], node), literal(node.arguments[2], node)]
          texts[other] = { one, other }
        }
      }
      ts.forEachChild(node, visit)
    }
    visit(source)
  }
  delete texts['']
  return texts
}

// ───────── The back end ─────────

/** Rust files and items without anything the user reads: tests, developer tools and the made-up runtime. */
const silent = /(^|\/)(\w*tests|descriptor_check|research)\.rs$/
const unread = [
  /^( *)#\[cfg\(test\)\]\n(?:\1#\[.*\]\n)*(?:\1[^\n]*;\n|[^]*?\n\1\}\n)/gm,
  /^fn \w*mock\w*\([^]*?\n\}\n/gm,
]
/** Texts that are no message: for developers, for other programs, or compared with stored ones. */
const other = /synthetic|\bmock\b|fixture|VI_LAUNCHER_DEV|\bdocs\/|^Accept: |^Receiving objects|^DEBIAN_FRONTEND|^Proton - |by VI Launcher from $|^\{\w+\}\/|\$\{?\w+=/i
/** The calls whose texts nobody but a developer sees. */
const inner = /(?:\b(?:panic|unreachable|todo|assert|assert_eq|assert_ne|debug_assert|println|eprintln)!\s*\((?:[^"]*,)?\s*|\.expect\(\s*)$/

/** The string literals of a Rust source, each with the code before it. */
function* literals(source) {
  let from = 0
  for (let at = 0; at < source.length;) {
    const rest = source.slice(at, at + 40)
    if (rest.startsWith('//')) {
      at = source.indexOf('\n', at)
      if (at < 0) return
    } else if (rest.startsWith('/*')) at = source.indexOf('*/', at) + 2
    else if (/^'(?:\\.[^']*|[^\\'])'/.test(rest)) at += /^'(?:\\.[^']*|[^\\'])'/.exec(rest)[0].length
    else if (/^b?r(#*)"/.test(rest) && !/\w/.test(source[at - 1] ?? '')) {
      const [open, marks] = /^b?r(#*)"/.exec(rest)
      at = source.indexOf(`"${marks}`, at + open.length) + 1 + marks.length
    } else if (rest[0] === '"') {
      let end = at + 1
      while (source[end] !== '"') end += source[end] === '\\' ? 2 : 1
      yield { text: source.slice(at + 1, end), before: source.slice(from, at) }
      at = from = end + 1
    } else at++
  }
}

/** A Rust literal as the text it stands for, with numbers for nameless values. */
function spoken(literal) {
  let number = 0
  return literal
    .replace(/\\\n\s*/g, '')
    .replace(/\\u\{([\da-f]+)\}/gi, (_, code) => String.fromCodePoint(parseInt(code, 16)))
    .replace(/\\(.)/g, (_, char) => ({ n: '\n', t: '\t' })[char] ?? char)
    .replace(/\{\{|\}\}|\{(\w*)(?::[^}]*)?\}/g, (all, name) => all === '{{' ? '{' : all === '}}' ? '}' : `{${name || ++number}}`)
}

const isText = (text, before) => {
  if (inner.test(before) || other.test(text) || /\n\S/.test(text) && /[;{}$]/.test(text)) return false
  const words = text.replace(/\{\w*\}/g, ' ')
  // A sentence, or a word that is the label of something.
  return /^[\p{Lu}{“]/u.test(text) && (/\p{Ll}{2,}.*\s.*\p{Ll}{2,}/su.test(words) || /\blabel:\s*(?:Some\()?$/.test(before) && /\p{Ll}{2}/u.test(words))
}

/** Every message in a Rust source. */
export const messagesOf = source => [...literals(unread.reduce((text, item) => text.replace(item, ''), source))]
  .map(({ text, before }) => ({ text: spoken(text), before }))
  .filter(({ text, before }) => isText(text, before))
  .map(({ text }) => text)

function messages(known) {
  const texts = {}
  const sources = join(root, 'src-tauri/src')
  for (const file of readdirSync(sources, { recursive: true }).filter(file => file.endsWith('.rs') && !silent.test(file)).sort()) {
    for (const text of messagesOf(readFileSync(join(sources, file), 'utf8'))) if (!(text in known)) texts[text] ??= text
  }
  return texts
}

// ───────── The languages ─────────

const names = text => (text.match(/\{\w+\}/g) ?? []).sort().join(' ')

/** What is wrong with the translation of a text, or nothing. */
export function mistake(text, english, translation) {
  if (typeof english === 'object') {
    if (typeof translation !== 'object') return 'needs its forms by number, such as {"one": …, "other": …}'
    const wrong = Object.keys(translation).find(form => !['zero', 'one', 'two', 'few', 'many', 'other'].includes(form))
    if (wrong) return `has the unknown form "${wrong}"`
    // The form for one may leave the number out: "a mod".
    const bad = Object.values(translation).find(form => form && ![names(text), names(text).replace(/\{count\} ?/, '').trim()].includes(names(form)))
    return bad === undefined ? null : `must have ${names(text) || 'no values'} in "${bad}"`
  }
  if (typeof translation !== 'string') return 'must be one text'
  return !translation || names(translation) === names(text) ? null : `must have ${names(text) || 'no values'} in "${translation}"`
}

const load = file => JSON.parse(readFileSync(join(folder, file), 'utf8'))
const print = value => `${JSON.stringify(value, null, 2)}\n`
const empty = english => typeof english === 'object' ? { other: '' } : ''

/** The file of a language with exactly the texts there are, in their order. */
const arranged = (language, english) => Object.fromEntries(['interface', 'messages'].map(part => [part,
  Object.fromEntries(Object.entries(english[part]).map(([text, value]) => [text, language[part]?.[text] ?? empty(value)]))]))

function run(command) {
  const texts = interfaceTexts()
  const english = { interface: texts, messages: messages(texts) }
  const others = readdirSync(folder).filter(file => file.endsWith('.json') && file !== 'en.json').sort()
  if (command === 'write' && !problems.length) {
    writeFileSync(join(folder, 'en.json'), print(english))
    for (const file of others) writeFileSync(join(folder, file), print(arranged(load(file), english)))
  } else if (readFileSync(join(folder, 'en.json'), 'utf8') !== print(english)) problems.push('src/languages/en.json is out of date. Run: npm run texts')
  for (const file of others) {
    const language = load(file)
    if (Intl.getCanonicalLocales(file.slice(0, -5))[0] !== file.slice(0, -5)) problems.push(`${file}: the name of the file must be the code of a language, such as de.json or pt-BR.json`)
    let done = 0
    const all = { ...english.interface, ...english.messages }
    for (const [text, translation] of Object.entries({ ...language.interface, ...language.messages })) {
      if (!(text in all)) continue
      const wrong = mistake(text, all[text], translation)
      if (wrong) problems.push(`${file}: "${text}" ${wrong}`)
      if (typeof translation === 'string' ? translation : translation.other) done++
    }
    console.log(`${file.slice(0, -5)}: ${Math.floor(100 * done / Object.keys(all).length)}% translated`)
  }
  if (problems.length) {
    console.error(problems.join('\n'))
    process.exit(1)
  }
  console.log(`${Object.keys(english.interface).length} texts of the pages and ${Object.keys(english.messages).length} messages are in ${relative(root, folder)}/en.json`)
}

if (process.argv[1] === import.meta.filename) {
  const command = process.argv[2]
  if (command !== 'write' && command !== 'check') {
    console.error('Usage: node scripts/languages.mjs write|check')
    process.exit(2)
  }
  run(command)
}
