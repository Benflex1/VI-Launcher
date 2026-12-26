import { availableParallelism } from 'node:os'
import { defineConfig, mergeConfig } from 'vitest/config'
import viteConfig from './vite.config'

// React's test utilities require the development build. A shell that exports
// NODE_ENV=production (some CI/container environments do) must not make the
// frontend test suite resolve the production React bundle.
process.env.NODE_ENV = 'test'

export default mergeConfig(viteConfig, defineConfig({
  test: {
    environment: 'jsdom',
    // Every worker is a process with a simulated browser in it. More than six
    // take twice the memory and finish no sooner, because the largest files
    // decide how long it takes.
    maxWorkers: Math.max(1, Math.min(6, availableParallelism() - 1)),
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.{test,spec}.{ts,tsx}', 'scripts/*.test.mjs'],
    css: false,
    restoreMocks: true,
    clearMocks: true,
    env: { NODE_ENV: 'test' },
  },
}))
