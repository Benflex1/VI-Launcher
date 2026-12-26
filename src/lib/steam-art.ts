import { scenePath, sceneOf } from './scenes'

/** The pictures of a runtime in the Steam library, as JPEG in base64. An empty
 * one could not be drawn; Steam then shows the name. */
export type SteamArt = { portrait: string; wide: string; hero: string }

/** Steam shows the name over the hero itself. */
const sizes = { portrait: [600, 900, true], wide: [920, 430, true], hero: [1920, 620, false] } as const

const load = (source: string) => new Promise<HTMLImageElement>((done, fail) => {
  const image = new Image()
  image.onload = () => done(image)
  image.onerror = () => fail(new Error(`${source} could not be loaded`))
  image.src = source
})

function draw(scene: HTMLImageElement, name: string, [width, height, named]: typeof sizes[keyof typeof sizes]) {
  const canvas = document.createElement('canvas')
  const paint = canvas.getContext('2d')
  if (!paint) return ''
  Object.assign(canvas, { width, height })
  const scale = Math.max(width / scene.naturalWidth, height / scene.naturalHeight)
  const [w, h] = [scene.naturalWidth * scale, scene.naturalHeight * scale]
  // What a scene is about is on its right.
  paint.drawImage(scene, (width - w) * .85, (height - h) / 2, w, h)
  if (named) {
    const shade = paint.createLinearGradient(0, height * .45, 0, height)
    shade.addColorStop(0, 'rgb(6 7 10 / 0)')
    shade.addColorStop(1, 'rgb(6 7 10 / .86)')
    paint.fillStyle = shade
    paint.fillRect(0, 0, width, height)
    const edge = 44
    let size = 84
    const font = () => { paint.font = `700 ${size}px "Archivo Variable", sans-serif` }
    for (font(); size > 30 && paint.measureText(name).width > width - 2 * edge; font()) size -= 2
    paint.fillStyle = '#fff'
    paint.fillText(name, edge, height - edge - 8, width - 2 * edge)
  }
  return canvas.toDataURL('image/jpeg', .9).split(',')[1] ?? ''
}

export async function steamArt(id: string, name: string): Promise<SteamArt> {
  try {
    const scene = await load(scenePath(sceneOf(id)))
    return { portrait: draw(scene, name, sizes.portrait), wide: draw(scene, name, sizes.wide), hero: draw(scene, name, sizes.hero) }
  } catch {
    return { portrait: '', wide: '', hero: '' }
  }
}
