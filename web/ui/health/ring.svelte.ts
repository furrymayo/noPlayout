// The session event ring and the Reset counters baseline (UI.md §6): module-level `$state`
// fed from the store by `startRing()`, so events are kept while Health is not on screen.
// `main.ts` (U0) should call `startRing()` once at start; Health.svelte calls it too, so the
// ring at least covers the time Health has been opened once. Reset counters only moves this
// window's baseline (m4-wording: no confirmation).

import { untrack } from 'svelte';
import { channelName, store } from '../lib/store.svelte.ts';
import type { HealthEvent } from '../lib/types.ts';
import { type Observed, observe, pushEvents } from './events.ts';
import type { CounterBaseline } from './recovery.ts';

export interface Ring {
  events: HealthEvent[];
  /** Per channel id. */
  baselines: Record<string, CounterBaseline>;
  /** Unix ms of the last Reset counters, else the engine's start. */
  since: number | null;
}

export const ring: Ring = $state({ events: [], baselines: {}, since: null });

let stop: (() => void) | null = null;

/** Observe the store's health/settings slices once per change; idempotent. */
export function startRing(now: () => number = () => Date.now()): () => void {
  if (stop) return stop;
  let generation = store.generation;
  let prev: Observed = { health: null, settingsRev: null, settingsStatus: null };
  stop = $effect.root(() => {
    $effect(() => {
      if (generation !== store.generation) {
        generation = store.generation;
        prev = { health: null, settingsRev: null, settingsStatus: null };
        untrack(() => { ring.events = []; ring.baselines = {}; ring.since = null; });
      }
      const next: Observed = {
        health: store.health,
        settingsRev: store.settings.rev,
        settingsStatus: store.settings.status,
      };
      const events = observe(prev, next, now(), (id) => channelName(id, store));
      prev = next;
      if (events.length) ring.events = pushEvents(ring.events, events);
    });
  });
  return stop;
}

/** "Counters since": the last reset, else the engine's start time from its uptime. */
export function countersSince(now: number = Date.now()): number | null {
  if (ring.since !== null) return ring.since;
  const h = store.health;
  return h ? now - h.engine.uptime_ms : null;
}

export function resetCounters(now: number = Date.now()): void {
  const baselines: Record<string, CounterBaseline> = {};
  for (const ch of store.health?.channels ?? []) {
    baselines[ch.id] = { dropped: ch.frames.dropped, duplicated: ch.frames.duplicated, restarts: ch.recovery?.restarts, failovers: ch.recovery?.failovers };
  }
  ring.baselines = baselines;
  ring.since = now;
  ring.events = [];
}

export function baselineFor(id: string): CounterBaseline {
  return ring.baselines[id] ?? { dropped: 0, duplicated: 0 };
}

/** Tests. */
export function resetRing(): void {
  stop?.();
  stop = null;
  ring.events = [];
  ring.baselines = {};
  ring.since = null;
}
