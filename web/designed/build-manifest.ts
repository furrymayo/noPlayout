// Pure Node build-contract helper. No engine embedding, runtime implementation or dependencies.
import { createHash } from 'node:crypto';
import { readFileSync, readdirSync, realpathSync } from 'node:fs';
import { isAbsolute, relative, resolve, sep } from 'node:path';
import type { Plugin } from 'vite';

export interface SourceInput { path: string; byteLength: number; sha256: string }
export interface SourceManifest { formatVersion: 1; sourceDigest: string; inputs: SourceInput[] }
export interface RuntimeManifest extends SourceManifest { artifact: SourceInput }
const sha256 = (bytes: Uint8Array) => createHash('sha256').update(bytes).digest('hex');
function sources(root: string, directory: string): string[] {
  return readdirSync(resolve(root, directory), { withFileTypes: true }).flatMap(entry => {
    const path = `${directory}/${entry.name}`;
    return entry.isDirectory() ? sources(root, path) : /\.(?:[cm]?[jt]s|json)$/.test(entry.name) && !/\.test\.[cm]?[jt]s$/.test(entry.name) ? [path] : [];
  });
}
/** Sorted UTF-8 source path NUL decimal BYTE length NUL exact bytes. No mtime dependence.
 * Include all production host sources, not just protocol.ts: clock/evaluator imports are valid.
 * The plugin also checks the actual resolved module graph against this inventory. */
export function sourceManifest(root: string): SourceManifest {
  const paths = [...new Set([
    ...sources(root, 'web/designed'), ...sources(root, 'web/shared'), ...sources(root, 'web/host'),
    'web/package.json', 'web/package-lock.json', 'web/tsconfig.json',
    'schemas/designed-graphic-v1.schema.json', 'crates/noplayout-core/src/designed/mod.rs',
    'crates/noplayout-core/src/designed/document.rs', 'crates/noplayout-core/src/designed/api.rs',
    'fixtures/designed/contracts/routes.json', 'fixtures/designed/contracts/gdd-schema.json',
  ])].sort();
  const digest = createHash('sha256');
  const inputs = paths.map(path => {
    const bytes = readFileSync(resolve(root, path));
    digest.update(path).update('\0').update(String(bytes.length)).update('\0').update(bytes);
    return { path, byteLength: bytes.length, sha256: sha256(bytes) };
  });
  return { formatVersion: 1, sourceDigest: digest.digest('hex'), inputs };
}
function assertStandalone(code: string): void {
  // Conservative artifact check in addition to Vite's resolved import/chunk metadata.
  if (/\bimport\s*(?:\(|["'{*])|\bexport\s*(?:\*|\{[^}]*\})\s*from\b|[#@]\s*sourceMappingURL\s*=/.test(code))
    throw new Error('Designed runtime must have no imports or source-map URLs');
}
export function runtimeBuildPlugin(root: string): Plugin {
  // Vite resolves symlinks by default; compare module ids to the same canonical root.
  root = realpathSync(root);
  const initial = sourceManifest(root);
  return {
    name: 'designed-source-digest',
    buildStart() { for (const input of initial.inputs) this.addWatchFile(resolve(root, input.path)); },
    generateBundle(_options, bundle) {
      const runtime = bundle['runtime.mjs'];
      if (Object.keys(bundle).length !== 1 || !runtime || runtime.type !== 'chunk' || runtime.imports.length || runtime.dynamicImports.length)
        this.error('Designed runtime must be one standalone runtime.mjs with no imports');
      if (runtime.exports.length !== 1 || runtime.exports[0] !== 'createDesignedRuntime')
        this.error('Designed runtime must export only named createDesignedRuntime, no default');
      const current = sourceManifest(root);
      if (current.sourceDigest !== initial.sourceDigest) this.error('Designed sources changed during build; rebuild');
      const declared = new Set(current.inputs.map(input => input.path));
      for (const id of this.getModuleIds()) {
        if (id.startsWith('\0')) continue; // Bundler virtual modules have no source bytes.
        const path = id.split('?')[0];
        if (!isAbsolute(path) || !declared.has(relative(root, path).split(sep).join('/')))
          this.error(`Undeclared resolved module outside the Designed source manifest: ${isAbsolute(path) ? relative(root, path) : path}`);
      }
      assertStandalone(runtime.code);
      const bytes = Buffer.from(runtime.code, 'utf8');
      const manifest: RuntimeManifest = { ...current, artifact: { path: 'runtime.mjs', byteLength: bytes.length, sha256: sha256(bytes) } };
      this.emitFile({ type: 'asset', fileName: 'runtime.sources.json', source: JSON.stringify(manifest, null, 2) + '\n' });
    },
  };
}
/** Integrity is NOT playability. A0's fresh, hash-matching throwing stub is never playable.
 * This is a build/test verifier, not E's engine build.rs. K can require playable bytes later. */
export function verifyRuntimeBuild(root: string, directory: string, requirePlayable = false): { manifest: RuntimeManifest; playable: boolean } {
  const manifest: RuntimeManifest = JSON.parse(readFileSync(resolve(directory, 'runtime.sources.json'), 'utf8'));
  const current = sourceManifest(root);
  if (manifest.formatVersion !== 1 || manifest.sourceDigest !== current.sourceDigest || !Array.isArray(manifest.inputs)
    || manifest.inputs.length !== current.inputs.length || manifest.inputs.some((input, index) => {
      const expected = current.inputs[index];
      return input.path !== expected.path || input.byteLength !== expected.byteLength || input.sha256 !== expected.sha256;
    })) throw new Error('Stale or mismatched Designed source manifest');
  const bytes = readFileSync(resolve(directory, 'runtime.mjs'));
  if (manifest.artifact?.path !== 'runtime.mjs' || manifest.artifact.byteLength !== bytes.length || manifest.artifact.sha256 !== sha256(bytes))
    throw new Error('Mismatched Designed runtime artifact');
  const code = bytes.toString('utf8');
  assertStandalone(code);
  if (code.includes('UNAVAILABLE')) throw new Error('Designed runtime is unavailable');
  const playable = !code.includes('TODO(M5-R)');
  if (requirePlayable && !playable) throw new Error('Designed runtime is a TODO stub, not playable');
  return { manifest, playable };
}
