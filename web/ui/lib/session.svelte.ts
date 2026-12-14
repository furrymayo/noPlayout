// The engine session (ADR 0128/0129): reads `engine_status` once a second, configures the
// HTTP client, runs the `/ws/events` client into the store and serves the refetch hooks
// (`GET /rundown`, `GET /playout`, `GET /settings`), each coalesced so a burst of frames costs
// one request. Screens never fetch state themselves; they read the store.

import { ApiError, call, configureApi, revFromEtag } from './api.ts';
import { engineStatus } from './app.ts';
import { EventsClient, type LinkReason } from './events.ts';
import { eventsUrl } from './routes.ts';
import {
  type EngineState,
  type FrameHooks,
  applyFrame,
  replaceDocument,
  replacePlayout,
  replaceSettings,
  noHooks,
  store,
} from './store.svelte.ts';
import type { EngineStatus, MediaList, PlayoutSnapshot, SettingsSnapshot, Show } from './types.ts';
import { mediaCompletion, registerMediaRead, startMediaNotices } from './media.svelte.ts';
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
  if (s.mode === 'starting') return 'starting';
  if (s.mode === 'attached' && !s.token && !store.engine.accessToken) return 'attachedNoToken';
  if (store.engine.state === 'tokenRequired') return 'tokenRequired';
  if (linkInfo.reason === 'unreachable') return 'unreachable';
  // GET health can return 200 before the event upgrade is ready. A live socket and
  // delivered state are the browser/app readiness evidence, not a nullable IPC sample.
  if (store.link === 'live' && (store.health || store.playout)) return 'running';
  return store.epoch !== null ? 'unreachable' : 'starting';
}

function applyStatus(s: EngineStatus): void {
  const e = store.engine;
  const origin = s.port ? `http://127.0.0.1:${s.port}` : null;
  e.mode = s.mode;
  e.port = s.port || null;
  e.origin = origin;
  e.token = s.token ?? null;
  e.dataDir = s.dataDir ?? null;
  e.error = s.error;
  e.state = engineStateOf(s);
}

export const REFETCH_RETRY_MS = 250;

/** Coalesces bursts, but an invalidation survives failures and too-old responses. */
function coalesced(run: (signal: AbortSignal) => Promise<boolean>, backoffWhileDown = false) {
  let retryMs = REFETCH_RETRY_MS;
  let running = false;
  let again = false;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let controller: AbortController | undefined;
  const go = async () => {
    if (stopped) return;
    running = true;
    controller = new AbortController();
    const timeout = setTimeout(() => controller?.abort(), 5000);
    let caughtUp = false;
    try { caughtUp = await run(controller.signal); }
    catch { /* Keep the invalidation pending until the engine answers. */ }
    finally {
      clearTimeout(timeout);
      running = false;
      if (stopped) return;
      if (caughtUp || store.link === 'live') retryMs = REFETCH_RETRY_MS;
      const rerun = again && (!backoffWhileDown || store.link === 'live');
      again = false;
      if (rerun) void go();
      else if (!caughtUp) timer = setTimeout(() => {
        timer = undefined;
        if (backoffWhileDown && store.link !== 'live') retryMs = Math.min(retryMs * 2, 5000);
        void go();
      }, retryMs);
    }
  };
  return {
    ask() {
      if (stopped) return;
      if (running) { again = true; return; }
      if (timer && backoffWhileDown && store.link !== 'live') return;
      if (timer) { clearTimeout(timer); timer = undefined; }
      void go();
    },
    recover() {
      retryMs = REFETCH_RETRY_MS;
      if (backoffWhileDown && timer && !stopped) {
        clearTimeout(timer); timer = undefined;
        void go();
      }
    },
    stop() { stopped = true; clearTimeout(timer); controller?.abort(); },
  };
}

export async function fetchRundown(signal?: AbortSignal): Promise<boolean> {
  if (!store.playout) return false;
  const generation = store.generation;
  const show = { ...store.playout.show };
  const r = await call<Show>('rundown', { signal });
  if (generation !== store.generation || show.id !== store.playout?.show.id) return false;
  return replaceDocument(r.body, store, show.revision);
}

export async function fetchPlayout(signal?: AbortSignal): Promise<boolean> {
  const generation = store.generation;
  const r = await call<PlayoutSnapshot>('playout', { signal });
  if (generation !== store.generation) return false;
  const applied = replacePlayout(r.body);
  if (applied && (!store.document || store.documentRevision !== store.playout?.show.revision)) hooks.rundownStale();
  if (applied && store.media === null) hooks.mediaChanged?.();
  return applied;
}

export async function fetchSettings(signal?: AbortSignal): Promise<boolean> {
  const generation = store.generation;
  const r = await call<SettingsSnapshot>('settingsGet', { signal });
  if (generation !== store.generation) return false;
  return replaceSettings(r.body.document, revFromEtag(r.etag) ?? r.body.rev, r.body.status);
}

export async function fetchMedia(signal?: AbortSignal): Promise<boolean> {
  if (!store.playout) return false;
  const generation = store.generation, show = store.playout.show.id, revision = store.mediaRevision;
  const r = await call<MediaList>('mediaList', { signal });
  if (generation !== store.generation || show !== store.playout?.show.id || revision !== store.mediaRevision) return false;
  // Older/malformed replies degrade to no list, never a guessed saved state or a hot-link.
  if (!r.body || !Array.isArray(r.body.media) || !Number.isSafeInteger(r.body.notSaved)) return true;
  store.media = r.body;
  return true;
}

let activeHooks: FrameHooks = noHooks;
export const hooks: FrameHooks = {
  rundownStale: () => activeHooks.rundownStale(),
  playoutStale: () => activeHooks.playoutStale(),
  settingsChanged: (rev) => activeHooks.settingsChanged(rev),
  mediaChanged: (payload) => { mediaCompletion(payload); activeHooks.mediaChanged?.(); },
};

/** Start the session; returns the stopper. */
export function startSession(): () => void {
  let stopped = false;
  const stopMediaNotices = startMediaNotices();
  const stopMediaRead = registerMediaRead(() => activeHooks.mediaChanged?.());
  // Socket identity is independent of the mutable store: Remote updates the store before
  // the IPC poll observes rotation. Only a new engine epoch invalidates state slices.
  let connectedOrigin: string | null = null;
  let connectedToken: string | null = null;
  const requireToken = () => {
    if (!stopped && (store.engine.token || store.engine.accessToken)) {
      events.noteTokenRequired();
      store.engine.state = 'tokenRequired';
      linkInfo.reason = 'tokenRequired';
    }
  };
  let refreshers: ReturnType<typeof coalesced>[] = [];
  const resetRefreshers = () => {
    refreshers.forEach((r) => r.stop());
    const rundown = coalesced(fetchRundown, true), playout = coalesced(fetchPlayout), settings = coalesced(fetchSettings), media = coalesced(fetchMedia, true);
    refreshers = [rundown, playout, settings, media];
    activeHooks = { rundownStale: rundown.ask, playoutStale: playout.ask, settingsChanged: settings.ask, mediaChanged: media.ask };
  };
  resetRefreshers();
  configureApi({
    generation: () => store.generation,
    origin: () => store.engine.origin,
    token: () => store.engine.token,
    accessToken: () => store.engine.accessToken,
    onBusy: (e) => onRestoreNeeded(e),
    onTokenRequired: requireToken,
    onUnreachable: () => {
      if (!stopped && store.engine.state === 'tokenRequired') events.noteUnreachable();
    },
  });
  const events = new EventsClient({
    url: (since) => {
      const { origin, token, accessToken, state } = store.engine;
      if (!origin || state === 'stopped') return null;
      return eventsUrl(origin, since, token || accessToken);
    },
    probeAuth: async () => {
      if (!store.engine.token && !store.engine.accessToken) return 'unknown';
      try { await call('settingsGet', { signal: AbortSignal.timeout(5000), retryHeld: false }); }
      catch (e) {
        if (e instanceof ApiError && e.kind === 'tokenRequired') return 'tokenRequired';
        if (e instanceof ApiError && e.kind === 'unreachable') return 'unreachable';
        // The bounded probe timing out also means HTTP could not reach the engine.
        if (e instanceof DOMException && (e.name === 'TimeoutError' || e.name === 'AbortError')) return 'unreachable';
      }
      return 'unknown';
    },
    onFrame: (frame) => {
      const newEpoch = frame.epoch !== store.epoch;
      if (newEpoch) resetRefreshers();
      applyFrame(frame, hooks);
      store.link = 'live';
      linkInfo.reason = 'ok';
      store.engine.state = 'running';
      if (newEpoch && frame.kind !== 'snapshot') hooks.playoutStale();
      if (!store.settings.document) hooks.settingsChanged(0);
    },
    onLink: (state, reason) => {
      const recovering = state === 'live' && store.link !== 'live';
      store.link = state;
      if (recovering) refreshers.forEach(r => r.recover());
      linkInfo.reason = reason;
      if (reason === 'tokenRequired') requireToken();
      if (reason === 'unreachable' && (store.engine.state === 'running' || store.engine.state === 'tokenRequired')) store.engine.state = 'unreachable';
      if (state !== 'live' && store.engine.state === 'running') store.engine.state = 'unreachable';
    },
  });
  const poll = async () => {
    if (stopped) return;
    try {
      const s = await engineStatus();
      if (stopped) return;
      applyStatus(s);
      if (connectedOrigin !== store.engine.origin || connectedToken !== store.engine.token) {
        connectedOrigin = store.engine.origin;
        connectedToken = store.engine.token;
        if (store.engine.state === 'tokenRequired') store.engine.state = 'starting';
        events.reconnect();
      }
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
    refreshers.forEach((r) => r.stop());
    activeHooks = noHooks;
    stopMediaNotices();
    stopMediaRead();
    store.generation += 1;
    events.stop();
  };
}
