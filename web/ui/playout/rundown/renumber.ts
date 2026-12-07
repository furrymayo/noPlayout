// Renumber (UI.md §2.7): the dialog's model. The engine renumbers (`Edit::renumber`); the
// preview line comes from the engine's GAP-E4 route once it exists, and until then the UI
// shows UI.md's "New Take IDs: 10–15" only for the one-run case it can compute exactly
// (a group, or the whole show in one run); group-by-tens / hundreds show no range.

import type { GroupNumbering, Renumber, RenumberScope, Show } from '../../lib/types.ts';
import { playout as W } from '../../wording/playout.ts';

export interface RenumberForm {
  scope: RenumberScope;
  start: number;
  step: number;
  grouping: GroupNumbering;
}

export function defaultForm(scope: RenumberScope, doc: Show): RenumberForm {
  const items = itemsInScope(scope, doc);
  const first = items[0]?.takeId ?? 1;
  return { scope, start: first > 0 ? first : 1, step: 1, grouping: 'continuous' };
}

export function itemsInScope(scope: RenumberScope, doc: Show) {
  if (scope === 'show') return doc.items;
  return doc.items.filter((i) => i.groupId === scope.group);
}

export function validForm(f: RenumberForm, count: number): boolean {
  return (
    Number.isInteger(f.start) &&
    Number.isInteger(f.step) &&
    f.start >= 1 &&
    f.step >= 1 &&
    count > 0 &&
    f.start + f.step * (count - 1) <= 9999
  );
}

/** The range line for a one-run renumber; `null` when the engine must compute it. */
export function localPreview(f: RenumberForm, count: number): string | null {
  if (!validForm(f, count)) return null;
  if (f.scope === 'show' && f.grouping !== 'continuous') return null;
  return W.RENUMBER_PREVIEW(f.start, f.start + f.step * (count - 1));
}

export function toEdit(f: RenumberForm): Renumber & { op: 'renumber' } {
  return { op: 'renumber', scope: f.scope, start: f.start, step: f.step, grouping: f.scope === 'show' ? f.grouping : 'continuous' };
}
