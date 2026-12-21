// @vitest-environment happy-dom
import { flushSync, mount, unmount } from 'svelte';
import { afterEach, beforeEach, expect, it } from 'vitest';
import type { HealthView } from '../lib/types.ts';
import { resetEpoch, resetStore, store } from '../lib/store.svelte.ts';
import { channelHealth, cleanStatus, onAirEntry, snapshot } from '../settings/fixtures.ts';
import Health from './Health.svelte';
import { resetRing } from './ring.svelte.ts';

let instance: ReturnType<typeof mount>;
const child = { state: 'ok' as const, pid: null, version: null, cef_version: null, chromium_version: null, paints: null, detail: null };
const health = (): HealthView => ({ engine: { state: 'running', version: 'test', pid: 1, uptime_ms: 1000 }, renderer: child, output: child, channels: [channelHealth({ frames: { ...channelHealth().frames, dropped: 5, duplicated: 2, last_drop_utc_ms: 1000 }, recovery: { standby: { state: 'ready', eligibility: 'exact', launchFailures: 0 }, instances: [{ instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 1284, copyOnAir: { fidelity: 'live', timers: [] } }], pages: [{ page: 'program-active', sinceLastMs: 3, lagMs: 3, behindSeq: 0 }], restarts: 2, failovers: 1 } })] });
const text = () => document.body.textContent ?? '';
beforeEach(() => { document.body.innerHTML = ''; resetRing(); resetStore(); store.settings = { document: null, rev: 1, status: cleanStatus() }; store.health = health(); store.playout = snapshot({ channels: { '1': { renderer: 'active', onAir: [onAirEntry()] } } }); });
afterEach(() => { unmount(instance); resetRing(); resetStore(); });
it('shows real output status, recovery and optional metrics, hides absent fields and future milestones', () => {
  instance = mount(Health, { target: document.body }); flushSync();
  expect(text()).toContain('All outputs sending'); expect(text()).toContain('10 Scorebug'); expect(text()).toContain('Live'); expect(text()).toContain('Page lag: program 3 ms');
  expect(text()).toContain('Failovers'); expect(text()).not.toContain('Render time'); expect(text()).not.toContain('Memory'); expect(text()).not.toContain('Data sources'); expect(text()).not.toContain('Web output');
});
it('Reset counters resets all displayed counters and does not reset the engine', () => {
  instance = mount(Health, { target: document.body }); flushSync();
  const b = [...document.querySelectorAll('button')].find((b) => b.textContent === 'Reset counters')!; b.click(); flushSync();
  for (const metric of ['dropped', 'duplicated', 'restarts', 'failovers']) expect(document.querySelector(`[data-metric=${metric}] .value`)?.textContent).toBe('0');
  expect(store.health!.channels![0]!.frames.dropped).toBe(5);
});
it('an engine epoch change drops the previous process counter baselines', () => {
  instance = mount(Health, { target: document.body }); flushSync();
  [...document.querySelectorAll('button')].find((b) => b.textContent === 'Reset counters')!.click(); flushSync();
  resetEpoch('new-test-epoch'); store.health = health(); flushSync();
  expect(document.querySelector('[data-metric=dropped] .value')?.textContent).toBe('5');
});
it('renders Off rows with no receiver count and one runtime action box for the whole screen', () => {
  const h = health(); h.channels![0]!.ndi.enabled = false;
  h.ndi = { runtime: { state: 'missing', version: null, searched: [], detail: null, install_url: null } }; store.health = h;
  instance = mount(Health, { target: document.body }); flushSync();
  expect(text()).toContain('No outputs turned on'); expect(document.querySelector('[data-testid=outputs-1]')?.textContent).toContain('Off');
  expect(document.querySelectorAll('[data-testid=runtime-missing]')).toHaveLength(1);
});
it.each([
  'On air it shows no image. The next TAKE shows the saved copy.',
  'On air it shows no image. The next TAKE loads the image from the web.',
])('D64-63 renders a blank-held warning red with the field prefix: %s', line => {
  const h = health();
  h.playout = { instances: [{ channel: '1', layer: 1, warning: `Away logo: ${line}`, warningTone: 'error' }], unknownTakeIds: [] } as unknown as NonNullable<HealthView['playout']>;
  store.health = h;
  instance = mount(Health, { target: document.body }); flushSync();
  const warning = [...document.querySelectorAll('p')].find(p => p.textContent?.includes(`Away logo: ${line}`))!;
  expect(warning.textContent).toBe(`● ! Away logo: ${line}`);
  expect(warning.classList.contains('error')).toBe(true);
  expect(warning.classList.contains('warn')).toBe(false);
});
it.each([
  ['Away logo: an engine warning with different wording.', 'error', '● ! '],
  ['Away logo: On air it shows no image. The next TAKE shows the saved copy.', 'warn', '▲ '],
] as const)('Health uses structured %s / %s regardless of warning words', (note, warningTone, glyph) => {
  const h = health();
  h.playout = { instances: [{ channel: '1', layer: 1, warning: note, warningTone }], unknownTakeIds: [] } as unknown as NonNullable<HealthView['playout']>;
  store.health = h;
  instance = mount(Health, { target: document.body }); flushSync();
  const warning = [...document.querySelectorAll('p')].find(p => p.textContent?.includes(note))!;
  expect(warning.textContent).toBe(`${glyph}${note}`);
  expect(warning.classList.contains(warningTone)).toBe(true);
  expect(warning.classList.contains(warningTone === 'error' ? 'warn' : 'error')).toBe(false);
});

it('keeps other recovery notes amber after an error-toned engine warning', () => {
  const h = health();
  h.channels![0]!.recovery!.instances[0]!.checkpoint = { overdueMs: 6000 };
  h.playout = { instances: [{ channel: '1', layer: 1, warning: 'Away logo: an engine warning.', warningTone: 'error' }], unknownTakeIds: [] } as unknown as NonNullable<HealthView['playout']>;
  store.health = h;
  instance = mount(Health, { target: document.body }); flushSync();
  const notes = [...document.querySelectorAll('[data-testid=channel-1] p')].filter(p => p.classList.contains('error') || p.classList.contains('warn'));
  expect(notes).toHaveLength(2);
  expect(notes[0]!.classList.contains('error')).toBe(true);
  expect(notes[1]!.classList.contains('warn')).toBe(true);
});

it('prefers the engine event ring including an empty ring, sorted newest first and capped', () => {
  const h = health(); h.events = [{ atUtcMs: 1, tone: 'ok', text: 'older engine event' }, { atUtcMs: 2, tone: 'warn', text: 'newer engine event' }]; store.health = h;
  instance = mount(Health, { target: document.body }); flushSync();
  const lines = [...document.querySelectorAll('[data-testid=event]')].map((e) => e.textContent);
  expect(lines[0]).toContain('newer engine event'); expect(lines[1]).toContain('older engine event');
  store.health = { ...h, events: [] }; flushSync(); expect(document.querySelectorAll('[data-testid=event]')).toHaveLength(0);
});
