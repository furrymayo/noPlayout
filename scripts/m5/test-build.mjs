// Actual build-artifact gate, not a source-string claim. Run from any directory.
import { createRequire } from 'node:module';
const { build } = await import(createRequire(new URL('../../web/package.json', import.meta.url)).resolve('vite'));
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
const root = fileURLToPath(new URL('../../', import.meta.url));
const scratch = mkdtempSync(join(tmpdir(), 'm5-build-'));
const web = join(root, 'web');
process.chdir(web);
try {
  for (const mode of ['production', 'm5-acceptance']) {
    if(process.env.NOPLAYOUT_M5_QUIET_WINDOW){
      let rc;
      do{rc=spawnSync('bash',[process.env.NOPLAYOUT_M5_QUIET_WINDOW],{stdio:'inherit'}).status;}while(rc===75);
      assert.equal(rc,0,'Studio quiet waiter failed');
    }
    const out = join(scratch, mode);
    await build({ configFile: join(web, 'vite.config.ts'), mode, build: {outDir: out} });
    const html = readFileSync(join(out, 'index.html'), 'utf8');
    const bytes = readdirSync(join(out, 'assets')).filter((p) => p.endsWith('.js')).map((p) => readFileSync(join(out, 'assets', p), 'utf8')).join('\n');
    const acceptance = mode === 'm5-acceptance';
    assert.equal(html.includes('noplayout-m5-acceptance'), acceptance);
    assert.equal(bytes.includes('m5_acceptance_finish'), acceptance);
    assert.equal(bytes.includes('__NOPLAYOUT_M5_BOOTSTRAP__'), acceptance);
    assert(!html.includes('/acceptance/entry.ts'), 'unbundled entry must never ship');
    console.log(`M5 BUILD ${mode}: driver ${acceptance ? 'included' : 'excluded'} PASS`);
  }
} finally { rmSync(scratch, {recursive: true}); }
