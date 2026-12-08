import { expect, it } from 'vitest';
import type { Health } from '../health.ts';
import { wizardRuntimeNotice } from './wizard.ts';
const h = (state: 'missing' | 'ok') => ({ ndi: { runtime: { state } }, channels: [] }) as unknown as Health;
it('the wizard keeps its Runtime found line after detection even if senders already report sending', () => {
  expect(wizardRuntimeNotice(null, h('ok'))).toBeNull();
  expect(wizardRuntimeNotice('missing', h('ok'))).toBe('found');
  expect(wizardRuntimeNotice('found', h('ok'))).toBe('found');
  expect(wizardRuntimeNotice('found', h('missing'))).toBe('missing');
});
