// ADR 0131 (ADR-E): the four hash routes and their defaults.
import { describe, expect, it } from 'vitest';
import { hrefFor, parseHash, sameRoute } from './router.ts';

describe('parseHash', () => {
  it.each([
    ['', { screen: 'playout' }],
    ['#', { screen: 'playout' }],
    ['#/', { screen: 'playout' }],
    ['#/playout', { screen: 'playout' }],
    ['#/edit', { screen: 'edit' }],
    ['#/nope', { screen: 'playout' }],
    ['#/setup', { screen: 'setup' }],
    ['#/settings', { screen: 'settings', section: 'general' }],
    ['#/settings/outputs', { screen: 'settings', section: 'outputs' }],
    ['#/settings/about', { screen: 'settings', section: 'about' }],
    ['#/settings/unknown', { screen: 'settings', section: 'general' }],
    ['#/health', { screen: 'health', window: false }],
    ['#/health?window=1', { screen: 'health', window: true }],
  ])('%s', (hash, route) => {
    expect(parseHash(hash)).toEqual(route);
  });

  it('round-trips through hrefFor', () => {
    for (const h of ['#/playout', '#/setup', '#/settings/hotkeys', '#/health', '#/health?window=1']) {
      expect(hrefFor(parseHash(h))).toBe(h);
    }
    expect(sameRoute(parseHash('#/settings'), parseHash('#/settings/general'))).toBe(true);
  });
});
