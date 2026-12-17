import { svelte } from '@sveltejs/vite-plugin-svelte';
import { defaultClientConditions, searchForWorkspaceRoot } from 'vite';
import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vitest/config';

// The Svelte UI lives in ui/ and builds to dist/ui, which the Tauri app embeds (tauri.conf.json).
// Tests run in node; a file that mounts a component opts into happy-dom with
// `// @vitest-environment happy-dom` (ADR 0131), and the browser resolve conditions make
// Svelte's client runtime the one those tests get.
export default defineConfig(({ mode }) => ({
  root: 'ui',
  base: './',
  plugins: [svelte(), ...(mode === 'm5-acceptance' ? [{
    name: 'noplayout-m5-acceptance',
    transformIndexHtml: { order: 'pre' as const, handler: () => [
      { tag: 'meta', attrs: { name: 'noplayout-m5-acceptance', content: '1' }, injectTo: 'head' as const },
      { tag: 'script', attrs: { type: 'module', src: '/acceptance/entry.ts' }, injectTo: 'body' as const },
    ] },
  }] : [])],
  build: {
    outDir: '../dist/ui',
    emptyOutDir: true,
    target: 'es2022',
  },
  ...(mode === 'test' ? {
    resolve: { conditions: ['browser', ...defaultClientConditions] },
    // About imports the real root NOTICE (including vendored dependencies).
    // Keep Vite's default test workspace plus this exact file, not the whole repo.
    server: { fs: { allow: [
      searchForWorkspaceRoot(fileURLToPath(new URL('.', import.meta.url))),
      fileURLToPath(new URL('../NOTICE', import.meta.url)),
    ] } },
  } : {}),
  test: {
    include: ['**/*.test.ts', '../host/**/*.test.ts'],
  },
}));
