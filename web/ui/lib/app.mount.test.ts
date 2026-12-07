// @vitest-environment happy-dom
import { afterEach, expect, it, vi } from 'vitest';
import { devEngine } from './app.ts';
afterEach(() => { history.replaceState({}, '', '/'); localStorage.clear(); sessionStorage.clear(); vi.restoreAllMocks(); });
it('P7 keeps the dev credential only in memory and scrubs URL and legacy storage', () => {
  const canary = 'SYNTHETIC_DEV_CANARY';
  localStorage.setItem('noplayout.devToken', 'old');
  sessionStorage.setItem('noplayout.devToken', 'old');
  history.replaceState({ keep: true }, '', `/?keep=1&token=${canary}&token=second#/health`);
  expect(devEngine().token).toBe(canary);
  expect(location.search).toBe('?keep=1');
  expect(location.hash).toBe('#/health');
  expect(history.state).toEqual({ keep: true });
  expect(localStorage.getItem('noplayout.devToken')).toBeNull();
  expect(sessionStorage.getItem('noplayout.devToken')).toBeNull();
  expect(devEngine().token).toBe(canary);
});
it('does not recover a legacy token from disk on load', async () => {
  vi.resetModules();
  localStorage.setItem('noplayout.devToken', 'SYNTHETIC_OLD');
  const app = await import('./app.ts');
  expect(localStorage.getItem('noplayout.devToken')).toBeNull();
  expect(app.devEngine().token).toBeNull();
});
