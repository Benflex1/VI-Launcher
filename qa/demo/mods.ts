/// <reference types="vite/client" />
import type { CatalogueCard, CataloguePage, CatalogueView, Offer, SetOffer, Update } from '@/lib/mods'

/** Mods that do not exist, with pictures made for this check. */
const files = import.meta.glob<string>('./pictures/*.webp', { eager: true, query: '?url', import: 'default' })
const shots: Record<string, string[]> = {
  cinecam: ['camera', 'heron', 'storm'], 'companion-pets': ['pets'], 'storm-season': ['storm', 'heron'], 'garage-plus': ['garage', 'camera'], 'wild-glades': ['heron', 'camera', 'storm', 'pets'],
}
const card = (id: string, name: string, author: string, category: string, downloads: number, version: string, released: number, size: number, summary: string): CatalogueCard => ({
  id, name, author, summary, kind: id === 'hookline' ? 'framework' : 'mod', categories: category.split(' '), downloads, version, released: `2026-12-${String(released).padStart(2, '0')}`, size: size * 1024, pictures: shots[id]?.length ?? 0, list: 'windows', icon: null,
})
const cards = [
  card('companion-pets', 'Companion Pets', 'Marlow', 'gameplay', 48_210, '1.1.3', 19, 42_000, 'Adopt a dog, take it along in the car and teach it to wait outside the shop.'),
  card('cinecam', 'CineCam', 'Ines Falk', 'camera', 39_870, '2.4.0', 21, 1900, 'A free camera with rails, depth of field and slow motion for your own films.'),
  card('hookline', 'Hookline', 'tidewater', 'tools', 35_004, '3.2.1', 22, 860, 'Loads script mods. Most of the others use it.'),
  card('garage-plus', 'Garage Plus', 'Okonedo', 'vehicles', 22_431, '0.9', 23, 12_400, 'Twelve more spaces, and every car keeps its paint, plates and dents.'),
  card('storm-season', 'Storm Season', 'Halden', 'gameplay', 18_902, '1.6', 24, 6300, 'Storms build up over days, bend the palms and flood low streets.'),
  card('dial-in', 'Dial In', 'radiocat', 'music', 15_377, '1.0.4', 11, 540, 'Plays your own music folder as a station, with a host who talks over the end.'),
  card('controller-icons', 'Controller Icons', 'pixelpier', 'menus', 14_120, '3.0', 8, 2100, 'Shows the buttons of the controller you really hold.'),
  card('wild-glades', 'Wild Glades', 'Ines Falk', 'gameplay camera', 12_046, '2.0', 20, 88_000, 'Forty more animals in the wetlands, with their own hours and habits.'),
  card('linen', 'Linen and Leather', 'seamstress', 'characters', 9811, '1.2', 17, 31_000, 'Sixty pieces of clothing, sorted by shop.'),
  card('two-lanes', 'Two Lanes', 'Okonedo', 'vehicles', 7340, '1.1', 14, 780, 'Traffic that signals, lets you in, pulls over for sirens, stops at crossings, keeps its distance in the rain, and no longer turns left from the right lane when you are in it.'),
  card('split-tide', 'Split Tide', 'halfmoon', 'coop', 5208, '0.4', 24, 9200, 'Two players on one computer, one screen each.'),
  card('chaos-vi', 'Chaos VI', 'Marlow', 'gameplay', 4877, '1.8', 6, 1200, 'Something unexpected every thirty seconds.'),
  card('lens-kit', 'Lens Kit', 'pixelpier', 'camera', 2210, '1.0', 24, 320, 'Old lenses for photo mode, with their flaws.'),
]
export const list: CatalogueView = { list: 'windows', generated: '2026-12-24T18:20:00Z', mods: cards, unavailable: null }

const page = (id: string): CataloguePage => {
  const mod = cards.find(card => card.id === id) ?? cards[0]
  return {
    ...mod, controls: '', code: null, upstream: null, homepage: `https://github.com/example/${mod.id}`, license: 'MIT', hotkeys: mod.id === 'storm-season' ? ['F7'] : [],
    description: 'The weather keeps its own calendar. A front needs two or three days to arrive; radio stations mention it before you see it.\n\nPeople take in chairs, boats stay in the harbour, and roads near the water can close.',
    howToUse: 'It works by itself. Press F7 to see the forecast for the next three days.',
    requires: mod.id === 'hookline' ? [] : [{ id: 'hookline', name: 'Hookline', min: '3.0' }], conflicts: mod.id === 'storm-season' ? ['Always Sunny'] : [],
    versions: [
      { version: mod.version, released: mod.released, size: mod.size, changelog: '## Changed\n\n- **Storms** no longer begin during a mission.\n- Palms bend with the wind instead of all to one side.\n  - Only the tall ones, for now.\n- `[Forecast] Days` in `storm.ini` can be up to 7.\n\n## Fixed\n\n- The forecast could show a day twice, see [the report](https://github.com/example/storm-season/issues/12).\n\n| Setting | Before | Now |\n| --- | --- | --- |\n| `Rain` | 0.8 | 1.0 |\n| `Wind` | 1.0 | 1.2 |\n\n```ini\n[Forecast]\nDays = 7\n```' },
      { version: '1.5', released: '2026-12-10', size: mod.size, changelog: '- First version with floods.' },
    ],
  }
}
const offer = (id: string): Offer => {
  const mod = cards.find(card => card.id === id) ?? cards[0]
  const step = (mod: CatalogueCard) => ({ id: mod.id, name: mod.name, author: mod.author, homepage: '', license: 'MIT', version: mod.version, download: mod.size, built: false, replaces: null, digest: null, asset: 'a' })
  return { installation: 'larpcity.1', id, name: mod.name, identity: 'i', steps: [step(cards[2]), step(mod)], download: mod.size + cards[2].size, turnsOff: [], sharedHotkeys: [{ key: 'F7', with: 'CineCam' }], missing: null }
}

const update = (id: string, had: string, changelog: string, more: Partial<Offer['steps'][number]> = {}, plain = true): Update => {
  const card = cards.find(card => card.id === id)!
  const { name, version, released, size } = card
  const step = { ...offer(id).steps[1], homepage: `https://github.com/example/${id}`, replaces: { version: had, listed: true, movedFrom: null }, ...more }
  return { plain, card, offer: { ...offer(id), steps: [step], download: size, sharedHotkeys: [] }, notes: [{ version, released, size, changelog }] }
}
/** Two that can be made at once and one that somebody else publishes now. */
export const updates: Update[] = [
  update('cinecam', '2.3.1', '## Changed\n\n- Rails can cross each other.\n- The camera stays above the water.\n\n## Fixed\n\n- Slow motion ended after a cut.'),
  update('controller-icons', '2.9', '- Shows the paddles on the back.'),
  update('chaos-vi', '1.7', '- Forty new surprises.', { homepage: 'https://github.com/chaos-crew/chaos-vi', replaces: { version: '1.7', listed: true, movedFrom: 'https://github.com/marlow/chaos-vi' } }, false),
]

/** A list from somebody else, with one mod of every kind. */
const set: SetOffer = {
  profile: 'Default', offer: { ...offer('storm-season'), name: '2 mods', turnsOff: [{ id: 'dial-in', name: 'Dial In' }] },
  mods: [
    { id: 'storm-season', name: 'Storm Season', version: '1.5', fate: 'install', gets: '1.6' },
    { id: 'cinecam', name: 'CineCam', version: '2.4.0', fate: 'on', has: '2.4.0' },
    { id: 'bank-heist', name: 'Bank Heist', version: '1.2', fate: 'own' },
    { id: 'pier-lights', name: 'pier-lights', version: '0.3', fate: 'missing', reason: 'It is not in the list of mods. Ask whoever shared it for the file.' },
  ],
}

/** The other list: nobody signs it, and most of its mods are built here. */
const forLinux: Record<string, string> = { 'controller-icons': 'phone apps', 'wild-glades': 'world' }
const dial = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48"><rect width="48" height="48" rx="11" fill="#1c5a63"/><circle cx="24" cy="24" r="13" fill="none" stroke="#ffe0b0" stroke-width="3"/><path d="M24 24l7-6" stroke="#ff8a5c" stroke-width="3" stroke-linecap="round"/></svg>'
const unsigned = cards.filter((_, at) => at % 3 !== 2).map(card => ({ ...card, list: 'native' as const, downloads: 0, icon: card.id === 'two-lanes' ? dial : null, categories: [forLinux[card.id] ?? card.categories[0]] }))
export const native: Record<string, unknown> = {
  mods_catalogue: { list: 'native', generated: '2026-12-25T15:03:03Z', mods: unsigned, unavailable: null } satisfies CatalogueView,
  mods_catalogue_entry: ({ id }: { id: string }): CataloguePage => ({
    ...page(id), ...unsigned.find(card => card.id === id)!, versions: [], license: '', requires: [], conflicts: [], hotkeys: [],
    // As they are published: everything in one line.
    description: 'Storms that build up over two or three days, with fronts that the radio mentions before you see them, palms that bend with the wind, floods in low streets and boats that stay in the harbour. People take in their chairs, shops near the water close early and the ferry stops. Afterwards the streets stay wet for hours, and what the wind took lies around until the morning.',
    controls: 'F7 or RB + D-Pad Up opens the forecast (rebindable in PengVIn > Mods); hold B / Circle to close it; Ctrl+Shift+F7: clear sky',
    howToUse: "Requires PengVIn 0.3.1 or newer and title build 1.0.2.1. F7 is also used by CineCam: rebind one of them. Uses about 300 MB of video memory while it rains (e.g. 5.1 instead of 4.8 GB at 1440p). Does not go with Always Sunny. Report bugs of the Linux version to pengvin-community-mods, not upstream.",
    homepage: `https://git.gtahub.st/pengvin-community/pengvin-community-mods/src/branch/main/${id}`,
    code: `https://git.gtahub.st/pengvin-community/pengvin-community-mods/src/commit/5282c034f584c458765d5747e4b97140d72ee366/${id}`,
    upstream: 'https://github.com/example/storms-of-old',
  }),
  mods_offer: ({ id }: { id: string }): Offer => {
    const { steps, ...rest } = offer(id)
    return { ...rest, download: 0, sharedHotkeys: [], steps: [{ ...steps[1], download: 0, built: true }],
      missing: { downloads: [{ name: 'Rust', size: 0 }], packages: ['git', 'gcc'], command: 'pacman -S --needed --noconfirm git gcc', help: null, optional: false } }
  },
}

export const modAnswers: Record<string, unknown> = {
  mods_share: 'vi-mods/1 companion-pets@1.1.3#5f0c2ab9d41e7763 cinecam@2.4.0#91b7e0ccf2a84d15 bank-heist@1.2#0e44d6a1b83f92c7',
  mods_set: set,
  mods_updates: [],
  mods_catalogue: list,
  mods_refresh_catalogue: false,
  mods_refresh_pictures: false,
  mods_catalogue_entry: ({ id }: { id: string }) => page(id),
  mods_offer: ({ id }: { id: string }) => offer(id),
  mods_picture: ({ id, index }: { id: string; index: number }) => files[`./pictures/${shots[id][index]}.webp`],
}
