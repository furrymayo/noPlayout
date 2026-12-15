import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import { sourceManifest } from './build-manifest';
const repo = fileURLToPath(new URL('../../', import.meta.url));
export default defineConfig({
  root: resolve(repo, 'web'),
  build: {
    outDir: 'dist/designed', emptyOutDir: false, target: 'es2022', minify: false,
    lib: { entry: resolve(repo, 'web/designed/identity-patch.ts'), name: 'noplayoutM5Identity', formats: ['iife'], fileName: () => 'identity.js' },
  },
  plugins: [{ name: 'identity-source-digest', generateBundle(_options, bundle) {
    const code = bundle['identity.js'];
    if (!code || code.type !== 'chunk' || code.imports.length || code.dynamicImports.length) this.error('Identity helper must be standalone');
    const bytes = Buffer.from(code.code);
    this.emitFile({ type: 'asset', fileName: 'identity.sources.json', source: JSON.stringify({ ...sourceManifest(repo), artifact: { path: 'identity.js', byteLength: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') } }, null, 2) + '\n' });
  } }],
});
