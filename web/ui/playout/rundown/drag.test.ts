import { describe, expect, it } from 'vitest';
import type { Row } from './derive.ts';
import { markFor, moveFor } from './drag.ts';

const row = (id: string, groupId: string | null): Row =>
  ({ kind: 'item', id, takeId: 1, name: id, groupId, meta: null, tag: null, chip: null, missing: false, selected: false, item: {} as never }) as Row;
const group = (id: string): Row => ({ kind: 'group', id, name: id, collapsed: false, count: 0 });

const rows: Row[] = [group('pre'), row('a', 'pre'), row('b', 'pre'), group('h1'), row('c', 'h1'), row('d', 'h1'), row('u', null)];

describe('drag', () => {
  it('markFor: above the middle is before, else after', () => {
    expect(markFor('a', 10, 0, 38)).toEqual({ rowId: 'a', where: 'before' });
    expect(markFor('a', 30, 0, 38)).toEqual({ rowId: 'a', where: 'after' });
  });

  it('after a row: one item after it in that group', () => {
    expect(moveFor(rows, 'c', { rowId: 'a', where: 'after' })).toEqual({ op: 'move', itemIds: ['c'], position: { groupId: 'pre', after: 'a' } });
  });

  it('before a row with a predecessor: after the predecessor', () => {
    expect(moveFor(rows, 'c', { rowId: 'b', where: 'before' })).toEqual({ op: 'move', itemIds: ['c'], position: { groupId: 'pre', after: 'a' } });
  });

  it('before the first row of a block: the whole block moves, the dropped item first', () => {
    expect(moveFor(rows, 'c', { rowId: 'a', where: 'before' })).toEqual({ op: 'move', itemIds: ['c', 'a', 'b'], position: { groupId: 'pre', after: null } });
    expect(moveFor(rows, 'a', { rowId: 'u', where: 'before' })).toEqual({ op: 'move', itemIds: ['a', 'u'], position: { groupId: null, after: null } });
  });

  it('drops that change nothing are null', () => {
    expect(moveFor(rows, 'a', { rowId: 'a', where: 'before' })).toBeNull();
    expect(moveFor(rows, 'b', { rowId: 'a', where: 'after' })).toBeNull();
    expect(moveFor(rows, 'a', { rowId: 'b', where: 'before' })).toBeNull();
    expect(moveFor(rows, 'a', { rowId: 'zz', where: 'after' })).toBeNull();
  });

  it('moving the first item of a block before its own second row keeps it first', () => {
    expect(moveFor(rows, 'c', { rowId: 'd', where: 'before' })).toBeNull();
  });
});
