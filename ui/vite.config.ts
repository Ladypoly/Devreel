import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defineConfig } from 'vite';

// `npm run build` writes ui/dist, which cargo embeds. It is checked in, so installing devreel needs no Node.
export default defineConfig({
  plugins: [svelte()],
  build: { target: 'es2022', assetsInlineLimit: 0, modulePreload: { polyfill: false } },
  server: { proxy: Object.fromEntries(['/api', '/media', '/thumb'].map((p) => [p, 'http://127.0.0.1:7340'])) },
});
