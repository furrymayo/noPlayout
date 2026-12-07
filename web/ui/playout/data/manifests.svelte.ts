// The manifest cache (ADR 0132): `GET /api/v1/library/{id}` once per graphic id, shared by
// the data panel (schema, custom actions) and the strip (pinned action names). A 404 marks the
// graphic missing (UI.md §2.5 "Item graphic missing"); a later import clears it through
// `forget()`. Reactive so a component's `$derived` re-runs when the manifest lands.

import { ApiError, call } from '../../lib/api.ts';
import type { LibraryGraphic, OgrafManifest } from '../../lib/types.ts';

export type ManifestEntry = { state: 'loading' } | { state: 'ready'; manifest: OgrafManifest } | { state: 'missing' } | { state: 'failed'; title: string };

export const manifests: Record<string, ManifestEntry> = $state({});

/** The graphic's manifest when loaded; starts the fetch the first time it is asked for. */
export function manifestFor(graphicId: string): OgrafManifest | null {
  const e = manifests[graphicId];
  if (!e) {
    void load(graphicId);
    return null;
  }
  return e.state === 'ready' ? e.manifest : null;
}

export function manifestState(graphicId: string): ManifestEntry {
  const e = manifests[graphicId];
  if (!e) {
    void load(graphicId);
    return { state: 'loading' };
  }
  return e;
}

/** Tests and a retry after an import: drop what is known about a graphic. */
export function forget(graphicId?: string): void {
  if (graphicId) delete manifests[graphicId];
  else for (const k of Object.keys(manifests)) delete manifests[k];
}

export async function load(graphicId: string): Promise<void> {
  if (manifests[graphicId]) return;
  manifests[graphicId] = { state: 'loading' };
  try {
    const r = await call<LibraryGraphic>('libraryGraphic', { params: { graphicId } });
    manifests[graphicId] = { state: 'ready', manifest: r.body.manifest };
  } catch (e) {
    if (e instanceof ApiError && e.kind === 'notFound') manifests[graphicId] = { state: 'missing' };
    else {
      // Not known yet: the next ask retries (the engine may still be starting).
      delete manifests[graphicId];
      if (e instanceof ApiError && e.kind !== 'unreachable' && e.kind !== 'starting' && e.kind !== 'stopped') {
        manifests[graphicId] = { state: 'failed', title: e.title };
      }
    }
  }
}
