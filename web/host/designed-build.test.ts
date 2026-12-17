import { createHash } from 'node:crypto';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { build } from 'vite';
import { describe, expect, it } from 'vitest';
import { sourceManifest, verifyRuntimeBuild } from '../designed/build-manifest';
import { designedBuildConfig } from '../designed/vite.config';
import { document as runtimeDocument, load } from './designed/support';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');

// Independent oracle: do not use the helper to enumerate, frame or hash the inputs.
function expectedPaths(root: string): string[] {
  const walk = (directory: string): string[] => readdirSync(resolve(root, directory), { withFileTypes: true }).flatMap(entry => {
    const path = `${directory}/${entry.name}`;
    return entry.isDirectory() ? walk(path) : /\.(?:[cm]?[jt]s|json)$/.test(entry.name) && !/\.test\.[cm]?[jt]s$/.test(entry.name) ? [path] : [];
  });
  return [...new Set([
    ...walk('web/designed'), ...walk('web/shared'), ...walk('web/host'),
    'web/package.json', 'web/package-lock.json', 'web/tsconfig.json',
    'schemas/designed-graphic-v1.schema.json', 'crates/noplayout-core/src/designed/mod.rs',
    'crates/noplayout-core/src/designed/document.rs', 'crates/noplayout-core/src/designed/api.rs',
    'fixtures/designed/contracts/routes.json', 'fixtures/designed/contracts/gdd-schema.json',
  ])].sort();
}
function independentlyCheck(root: string, output: string) {
  const manifest = JSON.parse(readFileSync(join(output, 'runtime.sources.json'), 'utf8'));
  const paths = expectedPaths(root);
  expect(manifest.formatVersion).toBe(1);
  expect(manifest.inputs.map((input: { path: string }) => input.path)).toEqual(paths);
  const framed: Uint8Array[] = [];
  for (const input of manifest.inputs) {
    const bytes = readFileSync(resolve(root, input.path));
    expect(input.byteLength).toBe(bytes.length); expect(input.sha256).toBe(sha256(bytes));
    framed.push(Buffer.from(`${input.path}\0${bytes.length}\0`, 'utf8'), bytes);
  }
  expect(manifest.sourceDigest).toBe(sha256(Buffer.concat(framed)));
  const artifact = readFileSync(join(output, 'runtime.mjs'));
  expect(manifest.artifact).toEqual({ path: 'runtime.mjs', byteLength: artifact.length, sha256: sha256(artifact) });
  expect(readdirSync(output).sort()).toEqual(['runtime.mjs', 'runtime.sources.json']);
  expect(artifact.toString()).not.toMatch(/\bimport\s*(?:\(|["'{*])|\bexport\s*(?:\*|\{[^}]*\})\s*from\b|[#@]\s*sourceMappingURL\s*=/);
  return manifest;
}
function withCopy(run: (root: string, output: string) => Promise<void>) {
  // The runner supplies TMPDIR on agent hosts; tmpdir also supports Windows TEMP/TMP in CI.
  const root = mkdtempSync(join(tmpdir(), 'noplayout-a0-build-'));
  for (const path of expectedPaths(repo)) {
    mkdirSync(dirname(resolve(root, path)), { recursive: true });
    copyFileSync(resolve(repo, path), resolve(root, path));
  }
  return run(root, join(root, 'web/dist/designed')).finally(() => rmSync(root, { recursive: true, force: true }));
}
const compile = (root: string) => build({ ...designedBuildConfig(root), configFile: false, logLevel: 'silent' });

describe('Designed runtime artifact integrity', () => {
  it('builds actual sources, independently verifies every digest and executes the runtime', () => withCopy(async (root, output) => {
    await compile(root);
    const manifest = independentlyCheck(root, output);
    const result = verifyRuntimeBuild(root, output, true);
    expect(result.manifest).toEqual(manifest); expect(result.playable).toBe(true);
    const module = await import(/* @vite-ignore */ pathToFileURL(join(output, 'runtime.mjs')).href);
    expect(Object.keys(module)).toEqual(['createDesignedRuntime']);
    const runtime = module.createDesignedRuntime(runtimeDocument(), { documentHash: 'e'.repeat(64) });
    expect(await runtime.load(load())).toEqual({ statusCode: 200 });
    expect(await runtime.playAction({ skipAnimation: true })).toEqual({ statusCode: 200, currentStep: 0 });
    const checkpoint = await runtime.customAction({ id: 'v_noplayout_checkpoint', payload: {} });
    expect(checkpoint.result.documentHash).toBe('e'.repeat(64));
    expect(checkpoint.result.currentSegment.segmentId).toBe('in');
    await runtime.dispose({});
    // Syntax/export shape ONLY: this inert class is not E's generator or a playable graphic.
    const combined = `${readFileSync(join(output, 'runtime.mjs'), 'utf8')}\nexport default class ContractOnlyGraphic {}\n`;
    const wrapper = await import(/* @vite-ignore */ `data:text/javascript;base64,${Buffer.from(combined).toString('base64')}`);
    expect(Object.keys(wrapper).sort()).toEqual(['createDesignedRuntime', 'default']);
    expect(wrapper.default.name).toBe('ContractOnlyGraphic');
    expect(typeof wrapper.createDesignedRuntime).toBe('function');
  }));
  it('detects a changed host input, corrupt output, tampered manifest, missing artifact and unavailable sentinel', () => withCopy(async (root, output) => {
    await compile(root);
    const manifestPath = join(output, 'runtime.sources.json');
    const artifactPath = join(output, 'runtime.mjs');
    const manifest = readFileSync(manifestPath); const artifact = readFileSync(artifactPath);
    const inputPath = join(root, 'web/host/clock.ts'); const original = readFileSync(inputPath);
    const before = sourceManifest(root).sourceDigest;
    writeFileSync(inputPath, Buffer.concat([original, Buffer.from('\n// freshness control\n')]));
    expect(sourceManifest(root).sourceDigest).not.toBe(before);
    expect(() => verifyRuntimeBuild(root, output)).toThrow(/source|stale/i);
    writeFileSync(inputPath, original);
    writeFileSync(artifactPath, Buffer.concat([artifact, Buffer.from('\n// corruption control\n')]));
    expect(() => verifyRuntimeBuild(root, output)).toThrow(/artifact/i);
    writeFileSync(artifactPath, artifact);
    const tampered = JSON.parse(manifest.toString()); tampered.inputs[0].sha256 = '0'.repeat(64);
    writeFileSync(manifestPath, JSON.stringify(tampered));
    expect(() => verifyRuntimeBuild(root, output)).toThrow(/source|manifest/i);
    rmSync(manifestPath);
    expect(() => verifyRuntimeBuild(root, output)).toThrow();
    writeFileSync(manifestPath, manifest);
    rmSync(artifactPath);
    expect(() => verifyRuntimeBuild(root, output)).toThrow();
    const sentinel = Buffer.from('export default "UNAVAILABLE";');
    const unavailable = JSON.parse(manifest.toString());
    unavailable.artifact = { path: 'runtime.mjs', byteLength: sentinel.length, sha256: sha256(sentinel) };
    writeFileSync(artifactPath, sentinel); writeFileSync(manifestPath, JSON.stringify(unavailable));
    expect(() => verifyRuntimeBuild(root, output)).toThrow(/unavailable/i);
  }));
  it('covers a real Vite-resolved host dependency and rejects modules outside the declared inputs', () => withCopy(async (root, output) => {
    const entry = join(root, 'web/designed/runtime.ts');
    const original = readFileSync(entry, 'utf8');
    writeFileSync(entry, `import { ServerClock } from '../host/clock';\nconsole.info(ServerClock.name);\n${original}`);
    await compile(root);
    const manifest = independentlyCheck(root, output);
    expect(manifest.inputs.some((input: { path: string }) => input.path === 'web/host/clock.ts')).toBe(true);
    mkdirSync(join(root, 'web/outside'), { recursive: true });
    writeFileSync(join(root, 'web/outside/probe.ts'), 'export const probe = 42;\n');
    writeFileSync(entry, `import { probe } from '../outside/probe';\nconsole.info(probe);\n${original}`);
    await expect(compile(root)).rejects.toThrow(/source manifest|undeclared/i);
  }));
  it('rejects sources changed during build', () => withCopy(async (root) => {
    const config = designedBuildConfig(root);
    await expect(build({ ...config, configFile: false, logLevel: 'silent', plugins: [...(config.plugins ?? []), {
      name: 'source-change-control', buildStart() {
        const path = join(root, 'web/shared/designed.ts');
        writeFileSync(path, `${readFileSync(path, 'utf8')}\n// concurrent source change\n`);
      },
    }] })).rejects.toThrow(/changed during build/i);
  }));
});
