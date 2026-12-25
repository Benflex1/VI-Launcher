import { fileURLToPath } from 'node:url'
import { mergeConfig } from 'vite'
import base from '../../vite.config'

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url))

/** The real pages with made-up answers instead of the back end. `npm run demo`
 * shows them in a browser; qa/layout-check.mjs builds and measures them. */
export default mergeConfig(base, { root: here('.'), publicDir: here('../../public'), build: { target: 'esnext' } })
