import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'

const read = (path: string) => readFileSync(resolve(process.cwd(), path), 'utf8')

describe('responsive layout coverage', () => {
  it('measures every headline the Play hero can show', () => {
    const play = read('src/components/play.tsx')
    const heading = play.match(/<h2>\{([^\n]*)\}<\/h2>/)?.[1]
    expect(heading).toBeTruthy()
    // Headlines are phrases; single-word literals are session kinds it compares.
    const shown = [...heading!.matchAll(/'([^']+ [^']+)'/g)].map(match => match[1]).sort()

    const check = read('qa/layout-check.mjs')
    const list = check.match(/const headlines = \[([\s\S]*?)\]/)?.[1]
    expect(list).toBeTruthy()
    const measured = [...list!.matchAll(/'([^']+)'/g)].map(match => match[1]).sort()

    expect(measured).toEqual(shown)
  })
})
