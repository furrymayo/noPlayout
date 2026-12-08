// @vitest-environment happy-dom
import { readFileSync } from 'node:fs';
import { afterEach, describe, expect, it } from 'vitest';
import type { GraphicEntry, OgrafManifest } from '../../lib/types.ts';
import { forget, manifestFor, manifests } from '../data/manifests.svelte.ts';
import { defaultsOf, fieldsOf, newRow, type FieldModel, type GddProperty } from '../data/schema-form/model.ts';
import { draftFor, library, resetLibrary, schemaDefaults } from './library.svelte.ts';

const ids = ['bball-scorebug', 'bball-lower-third', 'bball-matchup', 'bball-ticker', 'bball-stat-card', 'bball-sponsor-bug'];
function fixture(id: string): OgrafManifest {
  return JSON.parse(readFileSync(`${process.cwd()}/../fixtures/basketball-ograf-package/${id}/${id}.ograf.json`, 'utf8'));
}
function expected(manifest: OgrafManifest): Record<string, unknown> {
  const props = (manifest.schema as GddProperty).properties ?? {};
  return Object.fromEntries(Object.entries(props).filter(([, p]) => p.default !== undefined).map(([key, p]) => [key, p.default]));
}
// Change nested object rows as well as primitives: a shallow copy would corrupt the cache.
function mutate(value: Record<string, unknown>): void {
  for (const [key, v] of Object.entries(value)) {
    if (Array.isArray(v)) { (v[0] as Record<string, unknown>).changed = true; v.push({ changed: true }); }
    else if (v && typeof v === 'object') mutate(v as Record<string, unknown>);
    else value[key] = 'changed';
  }
}
afterEach(() => { resetLibrary(); forget(); });

describe.each(ids)('%s defaults from real Svelte caches', (id) => {
  it('schemaDefaults copies all defaults without throwing or sharing source data', () => {
    const plain = fixture(id);
    library.manifests[id] = plain;
    const proxied = library.manifests[id]!;
    expect(proxied.schema).not.toBe(plain.schema);
    let result!: Record<string, unknown>;
    expect(() => { result = schemaDefaults(proxied); }).not.toThrow();
    expect(result).toEqual(expected(plain));
    mutate(result);
    expect(schemaDefaults(proxied)).toEqual(expected(plain));
    expect(plain).toEqual(fixture(id));
  });

  it('draftFor keeps full defaults and owns its copy', () => {
    const plain = fixture(id);
    library.manifests[id] = plain;
    const entry: GraphicEntry = { id, manifestId: id, name: plain.name, current: 'hash', thumbnails: [], manifestUrl: '', versions: [] };
    let data!: Record<string, unknown>;
    expect(() => { data = draftFor(entry, library.manifests[id], { channelId: '1', layer: 1, liveUpdate: true }).data; }).not.toThrow();
    expect(data).toEqual(expected(plain));
    mutate(data);
    expect(schemaDefaults(library.manifests[id])).toEqual(expected(plain));
    expect(plain).toEqual(fixture(id));
  });

  it('defaultsOf copies the data-panel cache without throwing or sharing source data', () => {
    const plain = fixture(id);
    manifests[id] = { state: 'ready', manifest: plain };
    const schema = manifestFor(id)!.schema as GddProperty;
    expect(schema).not.toBe(plain.schema);
    let data!: Record<string, unknown>;
    expect(() => { data = defaultsOf(schema); }).not.toThrow();
    expect(data).toEqual(expected(plain));
    mutate(data);
    expect(defaultsOf(schema)).toEqual(expected(plain));
    expect(plain).toEqual(fixture(id));
  });

  it('newRow copies real row defaults from the data-panel cache', () => {
    const plain = fixture(id);
    manifests[id] = { state: 'ready', manifest: plain };
    const props = (manifestFor(id)!.schema as GddProperty).properties ?? {};
    for (const [key, property] of Object.entries(props)) {
      if (property.type !== 'array') continue;
      // Some fixture arrays are hidden; exercise their actual row schemas nonetheless.
      const field = fieldsOf({ properties: { [key]: { ...property, hidden: false } } })[0]!;
      const plainItem = ((plain.schema as GddProperty).properties![key]!).items!;
      let row!: Record<string, unknown>;
      expect(() => { row = newRow(field.item) as Record<string, unknown>; }).not.toThrow();
      expect(row).toEqual(defaultsOf(plainItem));
      mutate(row);
      expect(newRow(field.item)).toEqual(defaultsOf(plainItem));
    }
    expect(plain).toEqual(fixture(id));
  });
});

describe('newRow nested JSON defaults', () => {
  it('copies a proxied object field default, including arrays of objects', () => {
    const plain = fixture('bball-matchup');
    manifests.row = { state: 'ready', manifest: plain };
    const defaults = (manifestFor('row')!.schema as GddProperty).properties!.awayLineup!.default;
    const item: FieldModel = { key: '', label: '', kind: 'object', required: false, fields: [
      { key: 'lineup', label: '', kind: 'unsupported', required: false, default: defaults },
    ] };
    let row!: Record<string, unknown>;
    expect(() => { row = newRow(item) as Record<string, unknown>; }).not.toThrow();
    expect(row).toEqual({ lineup: expected(plain).awayLineup });
    mutate(row);
    expect(newRow(item)).toEqual({ lineup: expected(plain).awayLineup });
    expect(plain).toEqual(fixture('bball-matchup'));
  });

  it('copies a proxied item default, including arrays of objects', () => {
    const plain = fixture('bball-stat-card');
    manifests.row = { state: 'ready', manifest: plain };
    const defaults = (manifestFor('row')!.schema as GddProperty).properties!.stats!.default;
    const item: FieldModel = { key: '', label: '', kind: 'unsupported', required: false, default: defaults };
    let row!: unknown;
    expect(() => { row = newRow(item); }).not.toThrow();
    expect(row).toEqual(expected(plain).stats);
    mutate({ stats: row });
    expect(newRow(item)).toEqual(expected(plain).stats);
    expect(plain).toEqual(fixture('bball-stat-card'));
  });
});
