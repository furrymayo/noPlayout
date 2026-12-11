import { ApiError, createVariable, deleteItemLink, putItemLink, setVariable } from '../../../lib/api.ts';
import { applyChange, store } from '../../../lib/store.svelte.ts';
import { variables } from '../../../lib/variables.svelte.ts';
import { formatsFor, type FieldKind } from '../../../lib/variable-format.ts';
import type { ItemLink, VariableDraft, VariableView } from '../../../lib/types.ts';
import type { FieldModel } from '../schema-form/model.ts';
import { variablesW as W } from '../../../wording/variables.ts';
const nameKey = (name: string) => name.toLowerCase().replace(/[\s_]/g, '');
export function rankVariables(items: VariableView[], label: string, kind: FieldKind, search = '') {
  const filtered = items.filter(v => nameKey(v.name).includes(nameKey(search)));
  const names = filtered.filter(v => nameKey(v.name) === nameKey(label));
  const sameType = filtered.filter(v => v.type === (kind === 'integer' || kind === 'number' ? 'number' : kind === 'boolean' ? 'yesNo' : 'text'));
  const suggested = (names.length ? names : sameType).slice(0, 3);
  return { suggested, others: filtered.filter(v => !suggested.includes(v)) };
}
export function kindForField(f: FieldModel): FieldKind | null {
  return f.kind === 'select' ? 'choice' : ['text', 'multiline', 'color', 'path'].includes(f.kind) ? 'text' : f.kind === 'integer' || f.kind === 'number' || f.kind === 'boolean' ? f.kind : null;
}
export function draftForField(f: FieldModel, value: unknown): VariableDraft {
  if (f.kind === 'integer' || f.kind === 'number') return { name: f.label, type: 'number', start: Number(value ?? 0), min: f.min ?? null, max: f.max ?? null, steps: [-1,1,2,3] };
  if (f.kind === 'boolean') return { name: f.label, type: 'yesNo', start: value === true };
  return { name: f.label, type: 'text', start: String(value ?? ''), quickValues: f.options?.map(o => o.label) ?? [] };
}
export async function createFromField(itemId: string, f: FieldModel, value: unknown) {
  const response = await createVariable(draftForField(f, value));
  const kind = kindForField(f)!;
  const format = formatsFor(response.body.type, kind)[0]!;
  applyChange((await putItemLink(itemId, f.key, { variableId: response.body.id, ...(format === formatsFor(response.body.type, kind)[0] ? {} : { format }) })).body);
}
/** D4: preserve the variable's inverse semantics, not the field's input type. */
export function valueForSet(v: VariableView, format: ItemLink['format'], value: unknown): number | string | boolean {
  if (v.type === 'clock') return String(value);
  if (v.type === 'yesNo') return value === true;
  if (v.type === 'text') return String(value ?? '');
  const text = String(value ?? '').trim();
  if (format === 'ordinal') {
    const leading = text.match(/^[+-]?\d+/);
    if (!leading) throw new Error(W.WHOLE);
    return Number(leading[0]);
  }
  return format === 'identity' ? Number(value) : text;
}
export async function setLinked(v: VariableView, link: ItemLink, value: unknown) {
  return setVariable(v.remoteName, valueForSet(v, link.format, value));
}
let lastUnlink: { itemId: string; fieldKey: string; link: ItemLink; generation: number; show: string | undefined } | null = null;
export async function unlink(itemId: string, fieldKey: string, link: ItemLink) {
  const generation = store.generation, show = store.document?.id;
  applyChange((await deleteItemLink(itemId, fieldKey)).body);
  if (generation === store.generation && show === store.document?.id) lastUnlink = { itemId, fieldKey, link: { ...link }, generation, show };
}
export function undoUnlink(itemId: string | null): boolean {
  const u = lastUnlink;
  if (!u || u.itemId !== itemId || u.generation !== store.generation || u.show !== store.document?.id || !variables.byId.has(u.link.variableId)) return false;
  lastUnlink = null;
  void putItemLink(u.itemId, u.fieldKey, u.link).then(r => applyChange(r.body)).catch(reportLinkError);
  return true;
}
import { toast } from '../../../lib/ui.svelte.ts';
export function reportLinkError(e: unknown) { if (e instanceof ApiError && e.kind !== 'busy' && e.kind !== 'stale') toast(e.title, { tone: 'error' }); }
