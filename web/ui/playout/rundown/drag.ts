// Drag-to-reorder (UI.md §2.2; ADR-B: a drop indicator only, the list reorders from the
// engine's answer). Pure: where a pointer over a row means, and the `move` edit for a drop.

import type { Edit, ItemId, Position } from '../../lib/types.ts';
import type { Row } from './derive.ts';

export interface DropMark {
  rowId: ItemId;
  where: 'before' | 'after';
}

/** Above the row's middle = before it, else after it. */
export function markFor(rowId: ItemId, pointerY: number, rowTop: number, rowHeight: number): DropMark {
  return { rowId, where: pointerY - rowTop < rowHeight / 2 ? 'before' : 'after' };
}

/**
 * The `move` for dropping `itemId` at `mark`, or `null` when it would not move. A drop before
 * the first row of a group block moves the whole block (`after: null` = the block's end in the
 * engine's `Position`), so one transaction and one undo step.
 */
export function moveFor(rows: readonly Row[], itemId: ItemId, mark: DropMark): Edit | null {
  const items = rows.filter((r) => r.kind === 'item');
  const target = items.find((r) => r.id === mark.rowId);
  if (!target || target.id === itemId) return null;
  const groupId = target.groupId;
  const block = items.filter((r) => r.groupId === groupId).map((r) => r.id);
  const index = block.indexOf(target.id);
  if (mark.where === 'after') {
    const position: Position = { groupId, after: target.id };
    if (block[index + 1] === itemId) return null;
    return { op: 'move', itemIds: [itemId], position };
  }
  const previous = index > 0 ? block[index - 1] : null;
  if (previous === itemId) return null;
  if (previous) return { op: 'move', itemIds: [itemId], position: { groupId, after: previous } };
  const rest = block.filter((id) => id !== itemId);
  return { op: 'move', itemIds: [itemId, ...rest], position: { groupId, after: null } };
}
