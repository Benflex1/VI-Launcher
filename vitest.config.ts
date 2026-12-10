import { defineConfig, mergeConfig } from 'vitest/config'
import viteConfig from './vite.config'

// React's test utilities require the development build. A shell that exports
// NODE_ENV=production (some CI/container environments do) must not make the
// frontend test suite resolve the production React bundle.
process.env.NODE_ENV = 'test'

export default mergeConfig(viteConfig, defineConfig({
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    css: false,
    restoreMocks: true,
    clearMocks: true,
    env: { NODE_ENV: 'test' },
  },
}))
