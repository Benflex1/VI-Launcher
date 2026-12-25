#!/usr/bin/env node
// Fails when catalog/runtimes.json changed without a higher revision.
//
// Launchers keep the list with the highest revision, so a change without one
// would never reach anybody. The content itself is checked by the Rust tests.
//
// Usage: scripts/check-runtime-list.mjs [base]   (default: origin/master)
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

const path = 'catalog/runtimes.json'
const base = process.argv[2] ?? 'origin/master'
const git = (...args) => execFileSync('git', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] })

try {
  git('rev-parse', '--verify', `${base}^{commit}`)
} catch {
  console.error(`FAIL: '${base}' is not a commit`)
  process.exit(2)
}
let before
try {
  before = JSON.parse(git('show', `${base}:${path}`))
} catch {
  console.log(`runtime list: new, ${base} has none`)
  process.exit(0)
}
const after = JSON.parse(readFileSync(new URL(`../${path}`, import.meta.url), 'utf8'))
const content = ({ revision, ...rest }) => JSON.stringify(rest)
const changed = content(before) !== content(after)
if (after.revision < before.revision || (changed && after.revision === before.revision)) {
  console.error(`FAIL: ${path} changed, but its revision did not rise above ${before.revision}.`)
  console.error('Launchers keep the highest revision they know, so this change would never reach them.')
  process.exit(1)
}
console.log(`runtime list: revision ${after.revision}${changed ? `, up from ${before.revision}` : ', unchanged'}`)
