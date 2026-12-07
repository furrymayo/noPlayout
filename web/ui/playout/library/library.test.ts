import { describe, expect, it } from 'vitest';
import type { GraphicEntry } from '../../lib/types.ts';
import { draftFor, filterGraphics, libraryIds, schemaDefaults, stepCountOf, thumbnailFile } from './library.svelte.ts';

const entry = (over: Partial<GraphicEntry> = {}): GraphicEntry => ({
  id: 'g1',
  manifestId: 'bball-scorebug',
  name: 'Basketball – Scorebug',
  description: 'Score, clock and period',
  thumbnails: [{ file: 'thumbnails/1280x720.png', resolution: { width: 1280, height: 720 } }],
  current: 'abc',
  manifestUrl: '/ograf/v1/graphics/g1/manifest',
  versions: [],
  ...over,
});

describe('library helpers', () => {
  it('thumbnailFile takes the first listed file, null when none', () => {
    expect(thumbnailFile(entry())).toBe('thumbnails/1280x720.png');
    expect(thumbnailFile(entry({ thumbnails: [] }))).toBeNull();
    expect(thumbnailFile(entry({ thumbnails: [{ nope: 1 }, { file: 'x.webp' }] }))).toBe('x.webp');
  });

  it('schemaDefaults seeds new items from `default`', () => {
    const m = { id: 'x', name: 'x', schema: { type: 'object', properties: { home: { type: 'string', default: 'Home' }, score: { type: 'integer' } } } };
    expect(schemaDefaults(m)).toEqual({ home: 'Home' });
    expect(schemaDefaults(undefined)).toEqual({});
  });

  it('draftFor fills the ItemDraft shape', () => {
    const d = draftFor(entry(), { id: 'x', name: 'x', schema: { properties: { a: { default: 1 } } } }, { channelId: '1', layer: 1, liveUpdate: true });
    expect(d).toEqual({
      name: 'Basketball – Scorebug',
      graphic: { id: 'g1', versionHash: 'abc' },
      data: { a: 1 },
      target: { channelId: '1', layer: 1 },
      liveUpdate: true,
      mappings: [],
      pinnedActions: [],
    });
  });

  it('filterGraphics matches name or description, case-insensitive', () => {
    const list = [entry(), entry({ id: 'g2', name: 'Lower third', description: 'Name and detail' })];
    expect(filterGraphics(list, 'SCORE').map((g) => g.id)).toEqual(['g1']);
    expect(filterGraphics(list, 'detail').map((g) => g.id)).toEqual(['g2']);
    expect(filterGraphics(list, '  ').length).toBe(2);
    expect(filterGraphics(list, 'zzz')).toEqual([]);
  });

  it('libraryIds / stepCountOf from a state value', () => {
    const s = { graphics: [entry()], manifests: { g1: { id: 'x', name: 'x', stepCount: 3 } }, loading: false };
    expect(libraryIds(s)?.has('g1')).toBe(true);
    expect(libraryIds({ ...s, graphics: null })).toBeNull();
    expect(stepCountOf('g1', s)).toBe(3);
    expect(stepCountOf('g9', s)).toBeUndefined();
  });
});
