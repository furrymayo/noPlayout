// The engine session (ADR 0128/0129): reads `engine_status` once a second, configures the
// HTTP client, runs the `/ws/events` client into the store and serves the refetch hooks
// (`GET /rundown`, `GET /playout`, `GET /settings`), each coalesced so a burst of frames costs
// one request. Screens never fetch state themselves; they read the store.

import { ApiError, call, configureApi, revFromEtag } from './api.ts';
import { engineStatus } from './app.ts';
import { EventsClient, type LinkReason, type ProbeResult } from './events.ts';
import { eventsUrl } from './routes.ts';
import {
  type EngineState,
  type FrameHooks,
  applyFrame,
  replaceDocument,
  replacePlayout,
  replaceSettings,
  store,
} from './store.svelte.ts';
import type { EngineStatus, PlayoutSnapshot, SettingsSnapshot, Show } from './types.ts';
import { toast } from './ui.svelte.ts';

export const STATUS_POLL_MS = 1000;

/** The `busy` hook: U1's restore prompt registers here; until then the title is a toast. */
let onRestoreNeeded: (e: ApiError) => void = (e) => {
  toast(e.title, { tone: 'warn' });
};

export function registerRestoreHook(handler: (e: ApiError) => void): () => void {
  const previous = onRestoreNeeded;
  onRestoreNeeded = handler;
  return () => {
    onRestoreNeeded = previous;
  };
}

/** The last link reason, for the top bar's words. */
export const linkInfo: { reason: LinkReason } = $state({ reason: 'ok' });

/** `engine_status` → the engine slice's state (plan §1.1 "starting / unreachable / stopped"). */
export function engineStateOf(s: EngineStatus): EngineState {
  if (s.mode === 'none') return 'stopped';
  if (s.mode === 'attached' && !s.token) return 'attachedNoToken';
  if (!s.health) return 'starting';
  return 'running';
}

function applyStatus(s: EngineStatus): boolean {
  const e = store.engine;
  const origin = s.port ? `http://127.0.0.1:${s.port}` : null;
  const changed = e.origin !== origin || e.token !== (s.token ?? null);
  e.mode = s.mode;
  e.port = s.port || null;
  e.origin = origin;
  e.token = s.token ?? null;
  e.dataDir = s.dataDir ?? null;
  e.error = s.error;
  e.state = engineStateOf(s);
  return changed;
}

/** One in-flight request per kind; a second ask while one runs re-runs it once after. */
function coalesced(run: () => Promise<void>): () => void {
  let running = false;
  let again = false;
  const go = async () => {
    running = true;
    try {
      await run();
    } catch {
      // The link state carries engine trouble; a failed refetch is retried by the next frame.
    } finally {
      running = false;
      if (again) {
        again = false;
        void go();
      }
    }
  };
  return () => {
    if (running) {
      again = true;
      return;
    }
    void go();
  };
}

export async function fetchRundown(): Promise<void> {
  const r = await call<Show>('rundown');
  replaceDocument(r.body);
}

export async function fetchPlayout(): Promise<void> {
  const r = await call<PlayoutSnapshot>('playout');
  replacePlayout(r.body);
}

export async function fetchSettings(): Promise<void> {
  const r = await call<SettingsSnapshot>('settingsGet');
  replaceSettings(r.body.document, revFromEtag(r.etag) ?? r.body.rev, r.body.status);
}

export const hooks: FrameHooks = {
  rundownStale: coalesced(fetchRundown),
  playoutStale: coalesced(fetchPlayout),
  settingsChanged: coalesced(fetchSettings),
};

async function probe(): Promise<ProbeResult> {
  try {
    await call('health');
    return 'ok';
  } catch (e) {
    if (e instanceof ApiError && e.kind === 'starting') return 'starting';
    return 'down';
  }
}

/** Start the session; returns the stopper. */
export function startSession(): () => void {
  configureApi({
    origin: () => store.engine.origin,
    token: () => store.engine.token,
    accessToken: () => store.engine.accessToken,
    onBusy: (e) => onRestoreNeeded(e),
  });
  const events = new EventsClient({
    url: (since) => {
      const { origin, token, state } = store.engine;
      if (!origin || state === 'stopped') return null;
      return eventsUrl(origin, since, token);
    },
    onFrame: (frame) => {
      applyFrame(frame, hooks);
    },
    onLink: (state, reason) => {
      store.link = state;
      linkInfo.reason = reason;
      if (state === 'live') {
        if (!store.document) hooks.rundownStale();
        if (!store.settings.document) hooks.settingsChanged(0);
      }
    },
    probe,
  });
  let stopped = false;
  const poll = async () => {
    if (stopped) return;
    try {
      const s = await engineStatus();
      if (applyStatus(s)) events.reconnect();
    } catch (e) {
      store.engine.state = 'unreachable';
      store.engine.error = String(e);
    }
  };
  void poll();
  const timer = setInterval(() => void poll(), STATUS_POLL_MS);
  events.start();
  return () => {
    stopped = true;
    clearInterval(timer);
    events.stop();
  };
}
