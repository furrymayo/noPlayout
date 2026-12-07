import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defaultClientConditions } from 'vite';
import { defineConfig } from 'vitest/config';

// The Svelte UI lives in ui/ and builds to dist/ui, which the Tauri app embeds (tauri.conf.json).
// Tests run in node; a file that mounts a component opts into happy-dom with
// `// @vitest-environment happy-dom` (ADR 0131), and the browser resolve conditions make
// Svelte's client runtime the one those tests get.
export default defineConfig(({ mode }) => ({
  root: 'ui',
  base: './',
  plugins: [svelte()],
  build: {
    outDir: '../dist/ui',
    emptyOutDir: true,
    target: 'es2022',
  },
  ...(mode === 'test' ? { resolve: { conditions: ['browser', ...defaultClientConditions] } } : {}),
  test: {
    include: ['**/*.test.ts', '../host/**/*.test.ts'],
  },
}));
