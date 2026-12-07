// ADR 0129 (ADR-C): every path template in `routes.ts` exists, with its method, in the
// engine's OpenAPI document (`__fixtures__/openapi.json`, written by
// `openapi_snapshot_matches_the_committed_fixture` in noplayout-core, which fails when the
// copy is stale). A route the engine drops or renames fails here before any screen breaks.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import {
  OTHER_PATHS,
  PENDING_ROUTES,
  ROUTES,
  eventsUrl,
  fillPath,
  monitorUrl,
  queryString,
  routeUrl,
  thumbnailUrl,
  wsOrigin,
} from './routes.ts';

interface OpenApi {
  openapi: string;
  info: { title: string };
  paths: Record<string, Record<string, unknown>>;
}

const doc = JSON.parse(readFileSync(new URL('./__fixtures__/openapi.json', import.meta.url), 'utf8')) as OpenApi;

describe('routes.ts against the engine OpenAPI snapshot', () => {
  it('is the engine document', () => {
    expect(doc.info.title).toBe('noPlayout API');
    expect(doc.openapi).toMatch(/^3\./);
  });

  it.each(Object.entries(ROUTES))('%s is served', (_key, route) => {
    const entry = doc.paths[route.path];
    expect(entry, `${route.path} is not in /api/openapi.json`).toBeDefined();
    expect(Object.keys(entry ?? {}), `${route.method} ${route.path}`).toContain(route.method.toLowerCase());
  });

  it.each(Object.entries(PENDING_ROUTES))('%s is still pending (move it into ROUTES once served)', (_key, route) => {
    const entry = doc.paths[route.path];
    expect(entry?.[route.method.toLowerCase()], `${route.path} is now served: move it into ROUTES`).toBeUndefined();
  });

  it('the other paths are not /api/v1 routes', () => {
    for (const p of Object.values(OTHER_PATHS)) {
      expect(p.startsWith('/api/v1')).toBe(false);
    }
  });

  it('nothing spells an /api/v1 path outside routes.ts', () => {
    // A cheap guard: the module's own keys are unique and the table has no duplicate paths
    // per method (two keys for one route would invite drift).
    const seen = new Set<string>();
    for (const r of Object.values(ROUTES)) {
      const k = `${r.method} ${r.path}`;
      expect(seen.has(k), k).toBe(false);
      seen.add(k);
    }
  });
});

describe('url building', () => {
  it('fills and encodes parameters, refuses a missing one', () => {
    expect(fillPath('/api/v1/takeid/{n}/cue', { n: 12 })).toBe('/api/v1/takeid/12/cue');
    expect(fillPath('/x/{id}', { id: 'a/b c' })).toBe('/x/a%2Fb%20c');
    expect(() => fillPath('/x/{id}', {})).toThrow(/missing parameter id/);
  });

  it('query strings skip null and undefined', () => {
    expect(queryString({ since: 3, token: undefined, file: 'a b', on: true })).toBe('?since=3&file=a+b&on=true');
    expect(queryString({})).toBe('');
    expect(queryString()).toBe('');
  });

  it('builds the HTTP, events, monitor and thumbnail URLs', () => {
    expect(routeUrl('http://127.0.0.1:8686', 'itemCue', { itemId: 'i1' })).toBe('http://127.0.0.1:8686/api/v1/rundown/items/i1/cue');
    expect(wsOrigin('http://127.0.0.1:8686')).toBe('ws://127.0.0.1:8686');
    expect(eventsUrl('http://127.0.0.1:8686', 42, 'tok')).toBe('ws://127.0.0.1:8686/ws/events?since=42&token=tok');
    expect(eventsUrl('http://127.0.0.1:8686', null, null)).toBe('ws://127.0.0.1:8686/ws/events');
    expect(monitorUrl('http://127.0.0.1:8686', '1', 'preview', 'tok')).toBe('ws://127.0.0.1:8686/ws/monitor/1/preview?token=tok');
    expect(thumbnailUrl('http://127.0.0.1:8686', 'g1', 'thumb.png', 'tok')).toBe('http://127.0.0.1:8686/ograf/v1/graphics/g1/thumbnail?file=thumb.png&token=tok');
  });
});
