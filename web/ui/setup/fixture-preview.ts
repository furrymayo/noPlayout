// Test-only Vite entry. All values here are labelled fixtures, never live acceptance evidence.
import { flushSync, mount } from 'svelte';
import '../tokens.css';
import FixturePreview from './FixturePreview.svelte';
import { configureApi } from '../lib/api.ts';
import { store } from '../lib/store.svelte.ts';
import { channelHealth, cleanStatus, onAirEntry, snapshot, twoChannels } from '../settings/fixtures.ts';
import type { Settings, SettingsSnapshot } from '../lib/types.ts';
import type { SettingsSection } from '../shell/router.ts';
const query = new URLSearchParams(location.search);
const missing = query.has('missing');
let doc = twoChannels(); let rev = 1;
store.settings = { document: doc, rev, status: cleanStatus({ loadedFrom: query.get('page') === 'setup' ? 'defaults' : 'settings' }) };
store.engine = { ...store.engine, state: 'running', mode: 'attached', origin: null, port: 8686 };
store.link = 'live';
store.playout = snapshot({ channels: { '1': { renderer: 'active', onAir: [onAirEntry()] }, '2': { renderer: 'active', onAir: [] } } });
const child = { state: 'ok' as const, pid: null, version: null, cef_version: '156.0.31', chromium_version: '156', paints: null, detail: null };
const ch = channelHealth({ recovery: { standby: { state: 'ready', eligibility: 'ready-inexact', launchFailures: 0, inexact: [{ instanceId: 'i-scorebug', timers: [{ label: 'clock', kind: 'clock', behindMs: 1172000, declared: true }] }] }, instances: [{ instanceId: 'i-scorebug', generation: 1, layer: 1, cued: false, journalLen: 1284, copyOnAir: { fidelity: 'replayedTimed', rebuiltAtUtcMs: 1000, timers: [{ label: 'clock', kind: 'clock', behindMs: 482000, declared: true }] }, copyInStandby: { fidelity: 'replayedTimed', rebuiltAtUtcMs: 3000, timers: [{ label: 'clock', kind: 'clock', behindMs: 1172000, declared: true }] } }], pages: [{ page: 'program-active', sinceLastMs: 3, lagMs: 3, behindSeq: 0 }], failovers: 2, restarts: 1 }, memoryMb: 412, renderer: { ...child, paintMs: { avg: 6.1, budget: 16.7 } } });
if (missing) ch.ndi.senders = ch.ndi.senders.map((s) => ({ ...s, state: 'error', receivers: 0, detail: 'NDI Runtime not installed' }));
store.health = { engine: { state: 'running', version: '0.0.1', pid: 1, uptime_ms: 3600000 }, renderer: child, output: child, channels: [ch, channelHealth({ id: '2', name: 'Video Board', ndi: { enabled: true, layout: 'fill_key', fill_type: 'shaped', senders: [{ name: 'NOPLAYOUT Video Board FILL', kind: 'fill', state: missing ? 'error' : 'sending', receivers: missing ? 0 : 1, detail: missing ? 'NDI Runtime not installed' : null }] } })], remote: { eventClients: 1, httpRequestsPerMin: 22, lastCommand: { atUtcMs: 1000, text: 'setClock 10' } }, rosstalk: { enabled: false, state: 'off', port: 7788, tcpClients: 0, unknownCount: 0 }, events: [{ atUtcMs: 1000, tone: 'warn', text: 'Main switched to standby in 0.2 s: renderer stopped responding' }], ndi: { runtime: { state: missing ? 'missing' : 'ok', version: null, searched: [], detail: null, install_url: null } } };
configureApi({ origin: () => 'http://localhost', fetch: async (url, opts) => {
  if (String(url).endsWith('/settings') && opts?.method === 'PUT') { doc = JSON.parse(String(opts.body)) as Settings; rev++; return Response.json({ rev, warnings: [] }); }
  if (String(url).endsWith('/settings')) return Response.json({ document: doc, rev, status: cleanStatus() } satisfies SettingsSnapshot);
  return Response.json({});
} });
mount(FixturePreview, { target: document.getElementById('app')!, props: { page: query.get('page') ?? 'health', section: (query.get('section') ?? 'outputs') as SettingsSection } });
flushSync();
if (query.get('page') === 'setup') {
  const steps = ['format', 'channels', 'outputs', 'test'];
  const n = steps.indexOf(query.get('step') ?? 'format');
  for (let i = 0; i < n; i++) { document.querySelector<HTMLButtonElement>('[data-testid=next]')?.click(); await new Promise((r) => setTimeout(r, 20)); flushSync(); }
}
