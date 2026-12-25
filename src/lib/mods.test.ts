import { describe, expect, it } from 'vitest'
import { kindsOf, leftOver, lines, narrow, presence, type CatalogueCard, type LibraryModView, type ProfileView } from './mods'

const card = (id: string, more: Partial<CatalogueCard> = {}): CatalogueCard => ({
  id, name: id, author: 'Someone', summary: '', kind: 'mod', categories: ['gameplay'], downloads: 0, version: '1.0', released: '2026-12-01', size: 1, pictures: 0, ...more,
})
const listed = [
  card('Night Drive', { downloads: 5, released: '2026-12-20', categories: ['vehicles', 'camera'], summary: 'Headlights that light the road.' }),
  card('Pets', { downloads: 90, released: '2026-12-02', author: 'Ada' }),
  card('Radio', { downloads: 40, released: '2026-12-24', categories: ['music'], summary: 'A station for the night.' }),
  card('Odd', { categories: ['zoo'] }),
]
const names = (mods: CatalogueCard[]) => mods.map(mod => mod.name)

describe('Finding a mod', () => {
  it('sorts by downloads, date or name', () => {
    expect(names(narrow(listed, { text: '', kind: '', sort: 'popular' }))).toEqual(['Pets', 'Radio', 'Night Drive', 'Odd'])
    expect(names(narrow(listed, { text: '', kind: '', sort: 'new' }))).toEqual(['Radio', 'Night Drive', 'Pets', 'Odd'])
    expect(names(narrow(listed, { text: '', kind: '', sort: 'name' }))).toEqual(['Night Drive', 'Odd', 'Pets', 'Radio'])
  })

  it('looks for every word in name, author, summary and kind, names first', () => {
    expect(names(narrow(listed, { text: 'night', kind: '', sort: 'popular' }))).toEqual(['Night Drive', 'Radio'])
    expect(names(narrow(listed, { text: ' ADA ', kind: '', sort: 'popular' }))).toEqual(['Pets'])
    expect(names(narrow(listed, { text: 'vehicles road', kind: '', sort: 'popular' }))).toEqual(['Night Drive'])
    expect(narrow(listed, { text: 'night', kind: 'gameplay', sort: 'popular' })).toEqual([])
  })

  it('offers only kinds that are there, unknown ones last', () => {
    expect(kindsOf(listed)).toEqual(['gameplay', 'vehicles', 'camera', 'music', 'zoo'])
  })
})

/** Mods with what they need. `own`: from the user's disk. */
function has(mods: Record<string, { needs?: string[]; own?: boolean; version?: string; enabled?: boolean }>) {
  const library: LibraryModView[] = Object.entries(mods).map(([id, { needs = [], own, version = '1.0' }]) => ({ id, name: id, versions: [{
    digest: `d-${id}`, name: id, version, source: { kind: 'archive', name: `${id}.zip`, ...own ? {} : { asset: 'a' } }, importedAt: 0, totalBytes: 1, files: 1, plugins: [], dataFiles: 0,
    manifest: { schema: 1, id, name: id, version, authors: [], license: null, description: null, homepage: null, runtimes: [], requires: needs, conflicts: [] }, usedBy: [], deployed: false,
  }] }))
  const profile = { mods: Object.entries(mods).map(([id, { version = '1.0', enabled = true }]) => ({
    id, digest: `d-${id}`, enabled, name: id, version, consent: 'granted', declaration: null, plugins: [], missing: false, newer: null, previous: null, locked: false,
  })) } as unknown as ProfileView
  return { profile, library }
}

describe('What Play has of a listed mod', () => {
  it('tells the listed version from an older one and from the own copy', () => {
    const have = has({ on: {}, off: { enabled: false }, older: { version: '0.9' }, own: { own: true, version: '0.9' } })
    expect(['on', 'off', 'older', 'own', 'none'].map(id => presence(have, { id, version: '1.0' }))).toEqual(['on', 'off', 'older', 'own', 'none'])
  })
})

describe('What a removed mod leaves behind', () => {
  const left = (mods: Parameters<typeof has>[0], removed: string) => leftOver(has(mods), removed).map(mod => mod.id)

  it('is what only this mod needed, through every step', () => {
    expect(left({ pets: { needs: ['loader'] }, loader: { needs: ['base'] }, base: {} }, 'pets')).toEqual(['loader', 'base'])
  })
  it('is nothing that another mod needs, even one that is off', () => {
    expect(left({ pets: { needs: ['loader'] }, radio: { needs: ['loader'], enabled: false }, loader: { needs: ['base'] }, base: {} }, 'pets')).toEqual([])
    expect(left({ pets: { needs: ['loader', 'base'] }, radio: { needs: ['base'] }, loader: {}, base: {} }, 'pets')).toEqual(['loader'])
  })
  it('is never a mod from the user\'s own disk, nor one that is not there', () => {
    expect(left({ pets: { needs: ['loader', 'gone'] }, loader: { own: true } }, 'pets')).toEqual([])
  })
  it('ends when two mods need each other', () => {
    expect(left({ a: { needs: ['b'] }, b: { needs: ['a'] } }, 'a')).toEqual(['b'])
  })
})

describe('Release notes', () => {
  it('keep their words and lose their marks', () => {
    expect(lines('## Changed\n\n- **Faster** `load`, see [the guide](https://example.com)\n![shot](https://example.com/a.png)\n<b>Bold</b> words\n```\nsha256  file\n```\nEnd')).toEqual([
      { kind: 'heading', text: 'Changed' }, { kind: 'item', text: 'Faster load, see the guide' }, { kind: 'text', text: 'Bold words' }, { kind: 'text', text: 'End' },
    ])
  })
})
