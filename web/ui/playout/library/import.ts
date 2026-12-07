// "Import OGraf package" (UI.md §2.5 empty state, picker; m4-wording §2): a file input for
// the zip, the multipart upload, the success toast ("Imported Basketball – Scorebug", "· added
// as 16" when a rundown item was added) and the error dialog "This package can't be used"
// with the engine's `IMPORT_FAILED` title and `detail`.

import { ApiError } from '../../lib/api.ts';
import type { ImportResponse } from '../../lib/types.ts';
import { openDialog, toast } from '../../lib/ui.svelte.ts';
import { shell as S } from '../../wording/shell.ts';
import { errors as E } from '../../wording/errors.ts';
import { playout as W } from '../../wording/playout.ts';
import { importPackage } from './library.svelte.ts';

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

/** Import one package; shows the toast or the error dialog. Returns the import, or `null`. */
export async function runImport(file: File, opts: { addedAs?: (r: ImportResponse) => Promise<number | null> } = {}): Promise<ImportOutcome | null> {
  let imported: ImportResponse;
  try {
    imported = await importPackage(file);
  } catch (e) {
    if (e instanceof ApiError && e.kind === 'stale') return null;
    const title = e instanceof ApiError ? e.title : E.ANSWER_NOT_UNDERSTOOD;
    const detail = e instanceof ApiError ? e.detail : null;
    void openDialog({
      title: W.IMPORT_FAILED_TITLE,
      body: detail ? [title, detail] : [title],
      buttons: [{ id: 'close', label: S.BUTTON_CLOSE, isDefault: true }],
    });
    return null;
  }
  const takeId = opts.addedAs ? await opts.addedAs(imported) : null;
  toast(takeId !== null ? W.IMPORTED_ADDED(imported.name, takeId) : W.IMPORTED(imported.name));
  return { imported };
}
