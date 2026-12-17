import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { defineConfig, type UserConfig } from 'vite';
import { runtimeBuildPlugin } from './build-manifest.ts';

/** Explicit repository root also permits scratch-copy integrity tests, never source mutation. */
export function designedBuildConfig(repo: string): UserConfig {
  return {
    root: resolve(repo, 'web'),
    // TODO(M5-E): build.rs embeds only verified bytes; missing/stale => UNAVAILABLE and export
    // refusal. K packaging verifies freshness and rejects the TODO stub; see STATUS.md.
    plugins: [runtimeBuildPlugin(repo)],
    build: {
      outDir: 'dist/designed', emptyOutDir: true, target: 'es2022', sourcemap: false, minify: false,
      lib: { entry: resolve(repo, 'web/designed/runtime.ts'), formats: ['es'], fileName: () => 'runtime.mjs' },
    },
  };
}
export default defineConfig(designedBuildConfig(fileURLToPath(new URL('../../', import.meta.url))));
