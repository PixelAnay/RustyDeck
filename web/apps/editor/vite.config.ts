import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The editor runs in the PC's browser, so it targets modern engines (BLUEPRINT.md 14.1).
// In dev, /api and /ws go to the local agent listener (BLUEPRINT.md 10.3).
export default defineConfig({
  base: './',
  plugins: [svelte()],
  build: { target: 'es2022', outDir: 'dist', sourcemap: false },
  server: {
    proxy: {
      '/api': { target: 'http://127.0.0.1:47600', changeOrigin: false },
      '/ws': { target: 'ws://127.0.0.1:47600', ws: true },
      // The live preview embeds the panel that the agent serves (BLUEPRINT.md 14.2).
      '/panel': { target: 'http://127.0.0.1:47600', changeOrigin: false }
    }
  },
  test: { include: ['src/**/*.test.ts'] }
});
