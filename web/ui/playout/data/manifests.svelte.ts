// Shared manifest cache (ADR 0140): reads are pure, network work starts in effects.
import { ApiError, call } from '../../lib/api.ts';
import { store } from '../../lib/store.svelte.ts';
import type { LibraryGraphic, OgrafManifest } from '../../lib/types.ts';

export type ManifestEntry = { state: 'loading' } | { state: 'ready'; manifest: OgrafManifest } | { state: 'missing' } | { state: 'failed'; title: string };
export const manifests: Record<string, ManifestEntry> = $state({});
export const manifestCache = $state({ revision: 0 });
let generation = -1;
const requests = new Map<string, object>();

export function manifestFor(graphicId: string): OgrafManifest | null {
  const entry = manifests[graphicId];
  return entry?.state === 'ready' ? entry.manifest : null;
}

export function manifestState(graphicId: string): ManifestEntry {
  return manifests[graphicId] ?? { state: 'loading' };
}

/** Invalidate on retry/import; mounted consumers request again in an effect. */
export function forget(graphicId?: string): void {
  if (graphicId) {
    delete manifests[graphicId];
    requests.delete(graphicId);
  } else {
    for (const key of Object.keys(manifests)) delete manifests[key];
    requests.clear();
    generation = store.generation;
  }
  manifestCache.revision += 1;
}

/** Reload/import retires failed and in-flight entries, but never hides a ready form. */
export function reloadManifests(): void {
  if (generation !== store.generation) { forget(); return; }
  requests.clear();
  const ready: string[] = [];
  for (const [id, entry] of Object.entries(manifests)) {
    if (entry.state === 'ready') ready.push(id);
    else delete manifests[id];
  }
  manifestCache.revision += 1;
  for (const id of ready) void load(id, true);
}

export async function load(graphicId: string, refresh = false): Promise<void> {
  const started = store.generation;
  if (generation !== started) {
    generation = started;
    for (const key of Object.keys(manifests)) delete manifests[key];
    requests.clear();
  }
  if ((!refresh && manifests[graphicId]) || requests.has(graphicId)) return;
  const ready = manifests[graphicId]?.state === 'ready';
  const request = {};
  requests.set(graphicId, request);
  if (!ready) manifests[graphicId] = { state: 'loading' };
  const current = () => store.generation === started && requests.get(graphicId) === request;
  try {
    const response = await call<LibraryGraphic>('libraryGraphic', { params: { graphicId } });
    if (current()) manifests[graphicId] = { state: 'ready', manifest: response.body.manifest };
  } catch (error) {
    if (!current() || ready) return;
    if (error instanceof ApiError && error.kind === 'notFound') manifests[graphicId] = { state: 'missing' };
    else {
      delete manifests[graphicId];
      if (error instanceof ApiError && error.kind !== 'unreachable' && error.kind !== 'starting' && error.kind !== 'stopped') {
        manifests[graphicId] = { state: 'failed', title: error.title };
      }
    }
  } finally {
    if (requests.get(graphicId) === request) requests.delete(graphicId);
  }
}
