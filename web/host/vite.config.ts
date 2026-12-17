import { defineConfig, type UserConfig } from 'vite';

/**
 * Two pages, two self-contained bundles, built in two passes (`npm run build`):
 *   default mode: renderer.html -> ograf-host.js (program/preview/web pages). ONE module fetch on an
 *     on-air page, exactly as before M5 (t_68d562d2 first-load timing): no shared chunk, no preload.
 *   `--mode editor`: editor.html -> editor.js, the private editor page (ADR 0145 §11), written into
 *     the same dist/host without emptying it and without sharing a chunk with the renderer.
 * A single multi-entry pass would hoist the common host code into a `connection-<hash>.js` chunk
 * that every renderer page would then have to fetch; `host/host-bundle.test.ts` guards against it.
 */
export function hostBuildConfig(page: 'renderer' | 'editor'): UserConfig {
  const editor = page === 'editor';
  return {
    root: 'host',
    base: './',
    build: {
      outDir: '../dist/host', emptyOutDir: !editor, target: 'es2022',
      rolldownOptions: {
        input: editor ? 'host/editor.html' : 'host/renderer.html',
        output: { entryFileNames: editor ? 'editor.js' : 'ograf-host.js', chunkFileNames: '[name]-[hash].js', inlineDynamicImports: true },
      },
    },
  };
}

export default defineConfig(({ mode }) => hostBuildConfig(mode === 'editor' ? 'editor' : 'renderer'));
