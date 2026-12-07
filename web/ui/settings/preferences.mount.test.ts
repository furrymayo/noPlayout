// @vitest-environment happy-dom
import { flushSync } from 'svelte';
import { afterEach, expect, it } from 'vitest';
import { resetStore, store } from '../lib/store.svelte.ts';
import { defaultSettings, cleanStatus } from './fixtures.ts';
import { startPreferences } from './preferences.svelte.ts';
let stop: (() => void) | undefined;
afterEach(() => { stop?.(); stop = undefined; resetStore(); });
it('UI size follows only saved settings, including updates while Settings is closed', () => {
  const doc = defaultSettings(); doc.ui.uiScale = 1.25;
  store.settings = { document: doc, rev: 1, status: cleanStatus() };
  stop = startPreferences(); flushSync(); expect(document.documentElement.style.zoom).toBe('1.25');
  store.settings.document!.ui.uiScale = 1.1; flushSync(); expect(document.documentElement.style.zoom).toBe('1.1');
  store.settings.document = null; flushSync(); expect(document.documentElement.style.zoom).toBe('1');
});
