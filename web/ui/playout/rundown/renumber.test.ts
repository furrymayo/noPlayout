import { describe, expect, it } from 'vitest';
import type { Show } from '../../lib/types.ts';
import { defaultForm, itemsInScope, localPreview, toEdit, validForm } from './renumber.ts';

const doc = {
  groups: [{ id: 'g', name: '1st Half', collapsed: false }],
  items: [
    { id: 'a', takeId: 10, groupId: 'g' },
    { id: 'b', takeId: 11, groupId: 'g' },
    { id: 'c', takeId: 1, groupId: null },
  ],
} as unknown as Show;

describe('renumber model', () => {
  it('scope picks the items', () => {
    expect(itemsInScope({ group: 'g' }, doc).map((i) => i.id)).toEqual(['a', 'b']);
    expect(itemsInScope('show', doc).length).toBe(3);
  });

  it('defaults start at the first item in scope', () => {
    expect(defaultForm({ group: 'g' }, doc)).toEqual({ scope: { group: 'g' }, start: 10, step: 1, grouping: 'continuous' });
  });

  it('validity: whole numbers, within 1–9999, something to renumber', () => {
    expect(validForm({ scope: 'show', start: 10, step: 1, grouping: 'continuous' }, 6)).toBe(true);
    expect(validForm({ scope: 'show', start: 0, step: 1, grouping: 'continuous' }, 6)).toBe(false);
    expect(validForm({ scope: 'show', start: 9995, step: 1, grouping: 'continuous' }, 6)).toBe(false);
    expect(validForm({ scope: 'show', start: 1, step: 1, grouping: 'continuous' }, 0)).toBe(false);
    expect(validForm({ scope: 'show', start: 1.5, step: 1, grouping: 'continuous' }, 2)).toBe(false);
  });

  it('preview: "New Take IDs: 10–15" for one run; none for tens / hundreds', () => {
    expect(localPreview({ scope: { group: 'g' }, start: 10, step: 1, grouping: 'continuous' }, 6)).toBe('New Take IDs: 10–15');
    expect(localPreview({ scope: 'show', start: 10, step: 10, grouping: 'continuous' }, 3)).toBe('New Take IDs: 10–30');
    expect(localPreview({ scope: 'show', start: 10, step: 1, grouping: 'tens' }, 3)).toBeNull();
    expect(localPreview({ scope: 'show', start: 0, step: 1, grouping: 'continuous' }, 3)).toBeNull();
  });

  it('toEdit: a group scope is always one run', () => {
    expect(toEdit({ scope: { group: 'g' }, start: 10, step: 1, grouping: 'tens' })).toEqual({ op: 'renumber', scope: { group: 'g' }, start: 10, step: 1, grouping: 'continuous' });
    expect(toEdit({ scope: 'show', start: 1, step: 1, grouping: 'hundreds' }).grouping).toBe('hundreds');
  });
});
