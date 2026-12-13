// Adopted from Claude's UI-fix re-review PA1/PA2 (t_d0d66944).
import { afterEach, expect, it, vi } from 'vitest';
import { call, configureApi, resetApi } from './api.ts';
import { ALTERNATES, DEFAULT_BINDINGS, displayChord, resolve } from './hotkeys.ts';
import { ACTION_ROWS } from '../settings/hotkeys-edit.ts';

afterEach(resetApi);
const held = () => new Response(JSON.stringify({ title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }),
  { status: 409, headers: { 'content-type': 'application/problem+json', 'retry-after': '1' } });
const ok = () => new Response('{}', { status: 200, headers: { 'content-type': 'application/json' } });

it('PA1 Ctrl+Shift+Space agrees with Settings: NEXT STEP', () => {
  const row = ACTION_ROWS.find(r => r.typing === displayChord('Ctrl+Shift+Space'));
  expect(row?.action).toBe('nextStep');
  expect(ALTERNATES['Ctrl+Shift+Space']).toBe(row?.action);
  expect(resolve('Ctrl+Shift+Space', { screen: 'playout', dialogOpen: false, fieldFocused: true },
    { bindings: DEFAULT_BINDINGS, layout: 'standard' })).toMatchObject({ action: 'nextStep' });
});

it.each([['itemAction', { itemId: 'a', actionId: 'start' }], ['takeidAction', { n: 1, actionId: 'start' }]] as const)(
  'PA2 held %s is not re-sent behind a newer click', async (key, params) => {
    const posts: string[] = [];
    let release: (() => void) | undefined;
    configureApi({
      origin: () => 'http://localhost',
      sleep: () => new Promise<void>(r => { release = r; }),
      fetch: vi.fn(async url => { posts.push(String(url)); return posts.length === 1 ? held() : ok(); }),
    });
    const first = call(key, { params, body: {} }).catch(() => null);
    await new Promise(r => setTimeout(r, 0));
    await call(key, { params, body: {} });
    release?.(); await first;
    expect(posts).toHaveLength(2);
  });
