import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react()],
  build: {
    // Three.js (about 150 kB gzipped) is its own lazy chunk: the page and list load first.
    chunkSizeWarningLimit: 700,
  },
  // The unit tests never send analytics, even on a machine whose .env.local holds a real key.
  test: { env: { VITE_PUBLIC_POSTHOG_KEY: '', VITE_PUBLIC_POSTHOG_HOST: '' }, setupFiles: ['./src/test-setup.ts'] },
})
