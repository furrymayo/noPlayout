// m4-wording Q4: A→Z while there is no modified time; newest first once GAP-E7 lands.
import { describe, expect, it } from 'vitest';
import { sortShows } from './shows.ts';

describe('sortShows', () => {
  it('A→Z by name, case-insensitive, without modified times', () => {
    const out = sortShows([{ id: '1', name: 'home vs Away' }, { id: '2', name: 'Away day' }, { id: '3', name: 'Cup final' }]);
    expect(out.map((s) => s.name)).toEqual(['Away day', 'Cup final', 'home vs Away']);
  });

  it('newest first when every show has modifiedUtcMs', () => {
    const out = sortShows([
      { id: '1', name: 'Old', modifiedUtcMs: 100 },
      { id: '2', name: 'New', modifiedUtcMs: 300 },
      { id: '3', name: 'Mid', modifiedUtcMs: 200 },
    ]);
    expect(out.map((s) => s.name)).toEqual(['New', 'Mid', 'Old']);
  });

  it('a partial set of times keeps the A→Z order', () => {
    const out = sortShows([{ id: '1', name: 'B', modifiedUtcMs: 100 }, { id: '2', name: 'A' }]);
    expect(out.map((s) => s.name)).toEqual(['A', 'B']);
  });
});
