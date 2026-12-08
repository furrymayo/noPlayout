// "Import OGraf package" (UI.md §2.5, m4-wording §2): the unchanged native file input,
// a bounded readability probe/upload, a sticky busy toast and cause-specific errors.
// Engine refusals retain their original dialog; success retains the imported/added-as toast.

import { ApiError } from '../../lib/api.ts';
import type { ImportResponse } from '../../lib/types.ts';
import { dismissToast, openDialog, toast } from '../../lib/ui.svelte.ts';
import { shell as S } from '../../wording/shell.ts';
import { errors as E } from '../../wording/errors.ts';
import { playout as W } from '../../wording/playout.ts';
import { importPackage, loadLibrary } from './library.svelte.ts';

/** A new pick also cleans up webviews that never emit the native `cancel` event. */
const pendingPicks = new WeakMap<Document, () => void>();

/** Open the OS file picker for one `.zip`; `null` when the user cancels. */
export function pickZip(doc: Document = document): Promise<File | null> {
  pendingPicks.get(doc)?.();
  return new Promise((resolve) => {
    const input = doc.createElement('input');
    input.type = 'file';
    input.accept = '.zip,application/zip';
    input.style.display = 'none';
    doc.body.appendChild(input);
    let finished = false;
    const done = (file: File | null) => {
      if (finished) return;
      finished = true;
      pendingPicks.delete(doc);
      input.remove();
      resolve(file);
    };
    pendingPicks.set(doc, () => done(null));
    input.addEventListener('change', () => done(input.files?.[0] ?? null));
    input.addEventListener('cancel', () => done(null));
    input.click();
  });
}

export interface ImportOutcome {
  imported: ImportResponse;
}

/** Import one package at a time: read probe, upload and refresh (the rundown add runs after). */
let busy = false;
const READ_TIMEOUT_MS = 10_000;
const REFRESH_TIMEOUT_MS = 10_000;
const UPLOAD_BASE_MS = 60_000;
let readTimeoutMs = READ_TIMEOUT_MS;
let refreshTimeoutMs = REFRESH_TIMEOUT_MS;
let uploadBaseMs = UPLOAD_BASE_MS;
const UNREADABLE = Symbol('unreadable');
const TIMED_OUT = Symbol('timedOut');

/** Check before opening the picker; runImport also guards callers with an existing File. */
export function importInProgress(): boolean { return busy; }

/** Test seam only, not an operator setting. */
export function configureImport(opts: { readTimeoutMs?: number; uploadBaseMs?: number; refreshTimeoutMs?: number }): void {
  readTimeoutMs = opts.readTimeoutMs ?? READ_TIMEOUT_MS;
  uploadBaseMs = opts.uploadBaseMs ?? UPLOAD_BASE_MS;
  refreshTimeoutMs = opts.refreshTimeoutMs ?? REFRESH_TIMEOUT_MS;
}

/** 60 s plus 1 s per started 8 MiB (124 s at the engine's 512 MiB limit). */
export function uploadDeadlineMs(bytes: number): number {
  return uploadBaseMs + Math.ceil(bytes / (8 * 1024 * 1024)) * 1000;
}

async function ensureReadable(file: File): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      Promise.resolve().then(() => file.slice(0, 4).arrayBuffer()),
      new Promise<never>((_, reject) => { timer = setTimeout(() => reject(UNREADABLE), readTimeoutMs); }),
    ]);
  } catch {
    throw UNREADABLE;
  } finally {
    clearTimeout(timer);
  }
}

/** A successful POST stays successful even if the best-effort list refresh stalls. */
async function refreshLibrary(): Promise<void> {
  const controller = new AbortController();
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    await Promise.race([
      loadLibrary(controller.signal),
      new Promise<void>((resolve) => {
        timer = setTimeout(() => { resolve(); controller.abort(); }, refreshTimeoutMs);
      }),
    ]).catch(() => {});
  } finally {
    clearTimeout(timer);
  }
}

/** Import one package; shows the busy/success toast or a cause-specific error dialog. */
export async function runImport(file: File, opts: { addedAs?: (r: ImportResponse) => Promise<number | null> } = {}): Promise<ImportOutcome | null> {
  if (busy) return null;
  busy = true;
  let busyToast: number | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const deadlineMs = uploadDeadlineMs(file.size);
  let imported: ImportResponse;
  try {
    busyToast = toast(W.IMPORTING(file.name), { ms: 0 });
    await ensureReadable(file);
    const controller = new AbortController();
    // The race bounds our UI even if a webview fails to settle fetch on abort. Abort still
    // cancels the POST (including response-body reading), never the later list refresh.
    const deadline = new Promise<never>((_, reject) => {
      timer = setTimeout(() => { reject(TIMED_OUT); controller.abort(); }, deadlineMs);
    });
    imported = await Promise.race([importPackage(file, controller.signal), deadline]);
    clearTimeout(timer);
    await refreshLibrary();
  } catch (e) {
    if (e instanceof ApiError && e.kind === 'stale') return null;
    let title: string = W.IMPORT_FAILED_TITLE;
    let body: string[];
    if (e === UNREADABLE) {
      title = W.IMPORT_STOPPED_TITLE;
      body = [W.IMPORT_UNREADABLE(file.name)];
    } else if (e === TIMED_OUT) {
      title = W.IMPORT_STOPPED_TITLE;
      body = [W.IMPORT_TIMED_OUT(Math.ceil(deadlineMs / 1000))];
    } else if (e instanceof ApiError && (e.kind === 'unreachable' || e.kind === 'stopped')) {
      title = W.IMPORT_STOPPED_TITLE;
      body = [W.IMPORT_ENGINE_SILENT];
    } else {
      const reason = e instanceof ApiError ? e.title : E.ANSWER_NOT_UNDERSTOOD;
      const detail = e instanceof ApiError ? e.detail : null;
      body = detail ? [reason, detail] : [reason];
    }
    void openDialog({ title, body, buttons: [{ id: 'close', label: S.BUTTON_CLOSE, isDefault: true }] });
    return null;
  } finally {
    clearTimeout(timer);
    if (busyToast !== undefined) dismissToast(busyToast);
    busy = false;
  }
  // The package is published. The rundown add is best-effort and outside the busy state
  // (ADR 0170): a failed or stalled add can neither report a failed import nor hold the guard.
  let takeId: number | null = null;
  if (opts.addedAs) {
    try {
      takeId = await opts.addedAs(imported);
    } catch (e) {
      console.warn('import: package imported, but adding it to the rundown failed', e);
    }
  }
  toast(takeId !== null ? W.IMPORTED_ADDED(imported.name, takeId) : W.IMPORTED(imported.name));
  return { imported };
}
