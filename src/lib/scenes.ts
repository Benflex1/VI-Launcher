/** Places on the coast, as pictures in public/scenes. Every runtime has one,
 * so it is recognised before its name is read. */
const places: Record<string, string> = {
  larpcity: 'avenue',
  pengvin: 'marina',
  'victory-bogdy': 'causeway',
  vodka: 'skyline',
}
/** For runtimes that came later or from a folder. */
const others = ['highway', 'wetlands', 'skyline']

export function sceneOf(id?: string | null) {
  if (!id) return 'pier'
  return places[id] ?? others[[...id].reduce((sum, letter) => sum + letter.charCodeAt(0), 0) % others.length]
}
export const scenePath = (scene: string) => `/scenes/${scene}.webp`
export const picture = (scene: string) => `url(${scenePath(scene)})`
export const cover = (scene: string) => `url(/scenes/${scene}-cover.webp)`
