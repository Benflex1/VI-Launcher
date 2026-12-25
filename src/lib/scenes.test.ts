import { existsSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { cover, picture, sceneOf } from './scenes'

const file = (url: string) => `public${/^url\((.+)\)$/.exec(url)?.[1]}`

describe('The place of a runtime', () => {
  it('is its own for the runtimes that can be installed, and has both pictures', () => {
    const places = [undefined, 'larpcity', 'pengvin', 'victory-bogdy', 'vodka'].map(sceneOf)
    expect(new Set(places).size).toBe(places.length)
    for (const place of [...places, ...['a', 'b', 'c'].map(sceneOf)]) {
      expect(existsSync(file(picture(place)))).toBe(true)
      expect(existsSync(file(cover(place)))).toBe(true)
    }
  })

  it('stays the same for any other runtime', () => {
    expect(sceneOf('someone-elses-build')).toBe(sceneOf('someone-elses-build'))
    expect(sceneOf('someone-elses-build')).not.toBe(sceneOf(undefined))
  })
})
