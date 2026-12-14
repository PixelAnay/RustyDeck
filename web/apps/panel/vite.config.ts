import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Old Android WebViews (Chromium 80) are the floor, see BLUEPRINT.md.
export default defineConfig({
  base: './',
  plugins: [svelte()],
  build: { target: 'chrome80', cssTarget: 'chrome80', outDir: 'dist', sourcemap: false, assetsInlineLimit: 0 },
  // Tests mount Svelte components, so resolve the browser build of Svelte, not the server one.
  resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined,
  server: { proxy: { '/ws': { target: 'ws://127.0.0.1:7878', ws: true } } },
  test: { include: ['src/**/*.test.ts'], environment: 'happy-dom' }
});
