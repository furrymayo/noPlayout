import { variables } from '../../../lib/variables.svelte.ts';
import { store } from '../../../lib/store.svelte.ts';
import { dismissToast, toast, ui, type ToastAction } from '../../../lib/ui.svelte.ts';
import { datasourcesW as D } from '../../../wording/datasources.ts';
import { variablesW as W } from '../../../wording/variables.ts';
import { labelOf } from '../schema-form/model.ts';
import { manifestState } from '../manifests.svelte.ts';
export const deletedNotices = $state<Record<string, Record<string, string>>>({});
let selected: string | null = null;
const deletionToasts = new Map<string, number>();
export function deleteUndoToast(id: string, text: string, action: ToastAction) {
  const existing = ui.toasts.find(t => t.id === deletionToasts.get(id));
  const message = existing?.text ?? text;
  if (existing) dismissToast(existing.id);
  deletionToasts.set(id, toast(message, { ms: 10000, headline: message.match(/^.*? deleted\./)?.[0], action }));
}
export function noticeSelection(id: string | null) {
  if (id !== selected) {
    if (selected) delete deletedNotices[selected];
    if (id) delete deletedNotices[id];
  }
  selected = id;
}
variables.onDeleted((event, old) => {
  if (!old) return;
  const time = new Date().toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
  const fields = event.unlinked.map(({ itemId, fieldKey }) => {
    const item = store.document?.items.find(i => i.id === itemId);
    const manifest = item ? manifestState(item.graphic.id) : null;
    const props = manifest?.state === 'ready' ? manifest.manifest.schema?.properties as Record<string, Record<string, unknown>> | undefined : undefined;
    (deletedNotices[itemId] ??= {})[fieldKey] = W.DELETED_NOTICE(old.name, time);
    return W.FIELD_LABEL(item?.takeId ?? '', item?.name ?? '', labelOf(fieldKey, props?.[fieldKey] ?? {}));
  });
  const existing = ui.toasts.find(t => t.id === deletionToasts.get(event.id));
  const message = D.DELETED_FIELDS(old.name, fields);
  if (existing) { existing.text = message; existing.headline = D.DELETED(old.name); }
  else deletionToasts.set(event.id, toast(message, { ms: 10000, headline: D.DELETED(old.name) }));
});
