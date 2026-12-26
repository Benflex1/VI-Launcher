#!/usr/bin/env node
// Prints the text of a GitHub release: its notes, with links that work outside
// the repository. Fails when a link leads nowhere or the changelog has no dated
// section for the version.
//
// Usage: scripts/release-body.mjs [version]
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join, normalize } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = dirname(dirname(fileURLToPath(import.meta.url)))
const read = path => readFileSync(join(root, path), 'utf8')
const version = process.argv[2] ?? JSON.parse(read('package.json')).version
const problems = []

if (!read('CHANGELOG.md').split('\n').some(line => /^\d{4}-\d{2}-\d{2}$/.test(line.split(`## [${version}] - `)[1] ?? ''))) {
  problems.push(`CHANGELOG.md has no dated section for ${version}.`)
}
const notes = `docs/RELEASE-NOTES-v${version}.md`
if (!existsSync(join(root, notes))) problems.push(`${notes} is missing.`)
const body = problems.length ? '' : read(notes).replace(/\]\((?!https?:|#|mailto:)([^)\s]+)\)/g, (_, link) => {
  const [path, anchor] = link.split('#')
  const target = normalize(join('docs', path))
  if (!existsSync(join(root, target))) problems.push(`${notes} links to ${link}, which does not exist.`)
  // Pictures are shown, not looked at in the repository.
  const kind = /\.(png|jpe?g|webp|gif|svg)$/i.test(path) ? 'raw' : 'blob'
  return `](https://github.com/Benflex1/VI-Launcher/${kind}/v${version}/${target}${anchor ? `#${anchor}` : ''})`
})
if (problems.length) {
  console.error(problems.join('\n'))
  process.exit(1)
}
process.stdout.write(body)
