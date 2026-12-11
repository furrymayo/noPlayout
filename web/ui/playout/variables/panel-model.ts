import type { VariableView } from '../../lib/types.ts';

export function rowHeight(v: VariableView): number {
  return v.subLabel || (v.type === 'clock' && v.follows) ? 60 : 52;
}

/** A viewport contains only complete rows; paging/wheel never exposes half a control. */
export function pageEnd(items: VariableView[], start: number, height: number): number {
  let end = start, used = 0;
  while (end < items.length && used + rowHeight(items[end]!) <= height) used += rowHeight(items[end++]!);
  return end;
}
