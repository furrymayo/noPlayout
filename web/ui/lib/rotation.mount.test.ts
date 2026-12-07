// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
it('a rotated browser credential survives engine_status polls without URL or disk storage', async () => {
  vi.resetModules();
  const app = await import('./app.ts');
  app.adoptRotatedToken('ROTATED_SYNTHETIC');
  expect((await app.engineStatus()).token).toBe('ROTATED_SYNTHETIC');
  expect(location.search).not.toContain('ROTATED_SYNTHETIC');
  expect(localStorage.getItem('noplayout.devToken')).toBeNull();
  expect(sessionStorage.getItem('noplayout.devToken')).toBeNull();
});
