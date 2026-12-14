// Adopted from Claude's pass-2 check: PD1 full-map channels and PD2 reordered data patches.
import { afterEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import { applyFrame, resetStore, store } from './store.svelte.ts';
import { transportStatus } from './transport-status.svelte.ts';
afterEach(() => { resetApi(); resetStore(); });
const held = () => new Response(JSON.stringify({ title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }), { status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' } });
const entry = (journalLen: number) => ({ takeSeq: 1, layer: 1, instanceId: 'x', generation: 1, label: 'x', graphicName: 'g', phase: 'loaded', step: 0, stepCount: 1, atEnd: false, journalLen });
it('PD1 full-map channels frame where only channel 2 changed keeps channel 1 held title', async () => {
  resetStore();
  const epoch = 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa';
  applyFrame({ epoch, rev: 1, kind: 'heartbeat', payload: {} });
  configureApi({ origin: () => 'http://localhost', generation: () => store.generation, fetch: vi.fn(async () => held()) });
  await call('rundownOut', { body: { selector: { by: 'layer', channel: '1', layer: 1 } } }).catch(() => null);
  expect(transportStatus.title).toBe('Not sent: settings for Channel 1 are being applied. Try again in a moment.');
  applyFrame({ epoch, rev: 2, kind: 'channels', payload: { channels: { '1': { renderer: 'active', onAir: [] }, '2': { renderer: 'active', onAir: [entry(3)] } } } });
  expect(transportStatus.title).toBe('Not sent: settings for Channel 1 are being applied. Try again in a moment.');
});
it('PD2 skips held itemPatchData retry after a newer patch for the same item and field', async () => {
  const bodies: string[] = [];
  let release: (() => void) | undefined;
  configureApi({
    origin: () => 'http://localhost',
    sleep: () => new Promise<void>(r => { release = r; }),
    fetch: vi.fn(async (_u, init?: RequestInit) => { bodies.push(String(init?.body)); return bodies.length === 1 ? held() : new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } }); }),
  });
  const first = call('itemPatchData', { params: { itemId: 'a' }, body: { name: 'Smith' } }).catch(e => e);
  await new Promise(r => setTimeout(r, 0));
  await call('itemPatchData', { params: { itemId: 'a' }, body: { name: 'Smithers' } });
  release?.();
  expect(await first).toMatchObject({ kind: 'superseded' });
  expect(bodies).toEqual(['{"name":"Smith"}', '{"name":"Smithers"}']);
});

it.each([
  { itemId: 'b', body: { name: 'Jones' } },
  { itemId: 'a', body: { score: 2 } },
])('an unrelated patch ($itemId, $body) does not cancel the held field retry', async newer => {
  const bodies: string[] = [];
  let release: (() => void) | undefined;
  configureApi({
    origin: () => 'http://localhost',
    sleep: () => new Promise<void>(r => { release = r; }),
    fetch: vi.fn(async (_u, init?: RequestInit) => { bodies.push(String(init?.body)); return bodies.length === 1 ? held() : new Response('{}', { headers: { 'content-type': 'application/json' } }); }),
  });
  const first = call('itemPatchData', { params: { itemId: 'a' }, body: { name: 'Smith' } });
  await new Promise(r => setTimeout(r, 0));
  await call('itemPatchData', { params: { itemId: newer.itemId }, body: newer.body });
  release?.(); await first;
  expect(bodies).toEqual(['{"name":"Smith"}', JSON.stringify(newer.body), '{"name":"Smith"}']);
});
