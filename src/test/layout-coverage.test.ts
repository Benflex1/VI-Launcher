import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { headlines } from '@/components/play'

const read = (path: string) => readFileSync(resolve(process.cwd(), path), 'utf8')

describe('responsive layout coverage', () => {
  it('measures every headline the Play hero can show', () => {
    const shown = Object.values(headlines).sort()

    const check = read('qa/layout-check.mjs')
    const list = check.match(/const headlines = \[([\s\S]*?)\]/)?.[1]
    expect(list).toBeTruthy()
    const measured = [...list!.matchAll(/'([^']+)'/g)].map(match => match[1]).sort()

    expect(measured).toEqual(shown)
  })
})
