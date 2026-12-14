// The on-air host bundle stays self-contained (t_68d562d2 first-load timing): a program/preview/web
// renderer page fetches exactly one module, ./ograf-host.js, with no shared chunk and no preload.
// The private editor page (editor.js) is built in its own pass and may not share a chunk with it.
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { describe, expect, it } from 'vitest';
import { hostBuildConfig } from './vite.config';

const web = fileURLToPath(new URL('../', import.meta.url));
const scripts = (html: string) => [...html.matchAll(/<script[^>]*\ssrc="([^"]+)"/g)].map((m) => m[1]);
const siblingImports = (js: string) => [...js.matchAll(/(?:\bfrom\s*|\bimport\s*\(?\s*)["'](\.{1,2}\/[^"']+)["']/g)].map((m) => m[1]);

describe('host bundles', () => {
  it('ograf-host.js is the only module a renderer page loads; editor.js is separate and shares no chunk', async () => {
    const output = mkdtempSync(join(tmpdir(), 'noplayout-host-bundle-'));
    try {
      for (const page of ['renderer', 'editor'] as const) {
        const config = hostBuildConfig(page);
        await build({ ...config, root: resolve(web, 'host'), build: { ...config.build, outDir: output }, configFile: false, logLevel: 'silent' });
      }
      expect(readdirSync(output).sort()).toEqual(['editor.html', 'editor.js', 'ograf-host.js', 'renderer.html']);
      const renderer = readFileSync(join(output, 'renderer.html'), 'utf8');
      expect(scripts(renderer)).toEqual(['./ograf-host.js']);
      expect(renderer).not.toContain('modulepreload');
      const editor = readFileSync(join(output, 'editor.html'), 'utf8');
      expect(scripts(editor)).toEqual(['./editor.js']);
      expect(editor).not.toContain('modulepreload');
      for (const file of ['ograf-host.js', 'editor.js']) expect(siblingImports(readFileSync(join(output, file), 'utf8'))).toEqual([]);
      // The renderer bundle really is the whole host, not a stub that imports the rest at runtime.
      expect(readFileSync(join(output, 'ograf-host.js'), 'utf8')).toMatch(/CheckpointDeferred/);
    } finally { rmSync(output, { recursive: true, force: true }); }
  });
});
