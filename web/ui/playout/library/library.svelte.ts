// The library as Playout reads it (U1): the list (`GET /api/v1/library`), the manifests the
// rundown needs per graphic (`stepCount`, `schema` defaults; fetched once each), the
// multipart import, and the `ItemDraft` for "Add to rundown". The list is read on demand
// (picker open, after an import, Playout mount), never polled.

import { ApiError, call } from '../../lib/api.ts';
import { reloadManifests } from '../data/manifests.svelte.ts';
import type {
  AssignmentRule,
  ChannelId,
  GraphicEntry,
  GraphicId,
  ImportResponse,
  ItemDraft,
  LibraryGraphic,
  LibraryList,
  OgrafManifest,
} from '../../lib/types.ts';

export interface LibraryState {
  /** `null` until read; then every graphic in the library. */
  graphics: GraphicEntry[] | null;
  manifests: Record<GraphicId, OgrafManifest>;
  loading: boolean;
}

export const library: LibraryState = $state({ graphics: null, manifests: {}, loading: false });

let generation = 0;
let listRead = 0;

export function resetLibrary(): void {
  generation += 1;
  listRead += 1;
  library.graphics = null;
  library.manifests = {};
  library.loading = false;
  inFlight.clear();
  missing.clear();
}

export async function loadLibrary(signal?: AbortSignal): Promise<void> {
  const read = ++listRead;
  // A library reload/import can make a formerly missing graphic available.
  generation += 1;
  missing.clear();
  inFlight.clear();
  reloadManifests();
  for (const id of Object.keys(library.manifests)) void ensureManifest(id, true);
  library.loading = true;
  try {
    const r = await call<LibraryList>('libraryList', { signal });
    if (read === listRead) library.graphics = r.body.graphics;
  } finally {
    if (read === listRead) library.loading = false;
  }
}

const inFlight = new Map<GraphicId, Promise<void>>();
const missing = new Set<GraphicId>();

/** Read a graphic's manifest once; a missing graphic (404) is simply not in `manifests`. */
export function ensureManifest(id: GraphicId, refresh = false): Promise<void> {
  if ((!refresh && library.manifests[id]) || missing.has(id)) return Promise.resolve();
  const running = inFlight.get(id);
  if (running) return running;
  const current = generation;
  const p = call<LibraryGraphic>('libraryGraphic', { params: { graphicId: id } })
    .then((r) => {
      if (current === generation) library.manifests[id] = r.body.manifest;
    })
    .catch((error) => {
      if (current === generation && error instanceof ApiError && error.kind === 'notFound') missing.add(id);
    })
    .finally(() => { if (inFlight.get(id) === p) inFlight.delete(id); });
  inFlight.set(id, p);
  return p;
}

export function libraryIds(s: LibraryState = library): ReadonlySet<GraphicId> | null {
  return s.graphics ? new Set(s.graphics.map((g) => g.id)) : null;
}

/** The manifest's `stepCount` (OGraf v1: 1 by default, -1 = unknown), once read. */
export function stepCountOf(id: GraphicId, s: LibraryState = library): number | undefined {
  const n = s.manifests[id]?.stepCount;
  return typeof n === 'number' ? n : undefined;
}

/** The first thumbnail file the manifest lists, for the picker's `<img>`. */
export function thumbnailFile(entry: GraphicEntry): string | null {
  for (const t of entry.thumbnails) {
    const file = (t as { file?: unknown })?.file;
    if (typeof file === 'string' && file.length) return file;
  }
  return null;
}

/** Defaults from the manifest's schema (`properties[].default`), the data a new item starts with. */
export function schemaDefaults(manifest: OgrafManifest | undefined): Record<string, unknown> {
  const props = manifest?.schema?.properties;
  const out: Record<string, unknown> = {};
  if (!props || typeof props !== 'object') return out;
  for (const [key, def] of Object.entries(props as Record<string, unknown>)) {
    const d = (def as { default?: unknown })?.default;
    if (d !== undefined) out[key] = structuredClone(d);
  }
  return out;
}

export interface DraftOptions {
  channelId: ChannelId;
  layer: number;
  liveUpdate: boolean;
}

/** The `ItemDraft` for a library graphic (identity, group and Take ID come from the engine). */
export function draftFor(entry: GraphicEntry, manifest: OgrafManifest | undefined, opts: DraftOptions): ItemDraft {
  return {
    name: entry.name,
    graphic: { id: entry.id, versionHash: entry.current },
    data: schemaDefaults(manifest),
    target: { channelId: opts.channelId, layer: opts.layer },
    liveUpdate: opts.liveUpdate,
    mappings: [],
    pinnedActions: [],
  };
}

/** Picker search: name or description, case-insensitive. */
export function filterGraphics(graphics: readonly GraphicEntry[], text: string): GraphicEntry[] {
  const q = text.trim().toLowerCase();
  if (!q) return [...graphics];
  return graphics.filter((g) => g.name.toLowerCase().includes(q) || (g.description ?? '').toLowerCase().includes(q));
}

/** `POST /api/v1/library/import` (multipart field `file`); throws `ApiError` (422 + `detail`, 413). */
export async function importPackage(file: File, signal?: AbortSignal): Promise<ImportResponse> {
  const form = new FormData();
  form.append('file', file, file.name);
  const r = await call<ImportResponse>('libraryImport', { body: form, signal });
  await loadLibrary(signal).catch(() => {});
  return r.body;
}

export type { AssignmentRule };
