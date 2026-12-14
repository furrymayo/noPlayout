// Types for probe.mjs (the checkpoint-probe wrapper is plain JavaScript so the same bytes serve
// vitest and the real-CEF package; see probe.mjs).
import type { Data, Document } from '../../../web/shared/designed';
import type { DesignedRuntime, RuntimeFactory, RuntimeInjection } from '../../../web/designed/runtime-contract';

export type { Data, Document, DesignedRuntime, RuntimeFactory, RuntimeInjection };

export declare const PROBE_KEYS: readonly ['a', 'b', 'c'];
export type ProbeKey = (typeof PROBE_KEYS)[number];
export declare const PROBE_BUMP: 'probe_bump';
/** Sets the document's `reject` field to 1 (journaled, carried in state): every later cut whose
 * state says `reject > 0` is answered 500 by `v_noplayout_restore` on the restoring page (PLAN
 * §2.13.6 test 2 on a real page, where no test code can reach the fresh page's hooks). */
export declare const PROBE_ARM_REJECT: 'probe_arm_reject';
/** `hold`: latch until `hooks.release(key)` (unit tests). `holdMs`: the page's own timer resolves
 * the call after that many milliseconds (real CEF pages, where nothing can call `release`). */
export interface BumpPayload { key: ProbeKey; hold?: boolean; holdMs?: number }

export interface ProbeHooks {
  /** Resolve every held `probe_bump` for `key`, in dispatch order. */
  release(key: ProbeKey): void;
  /** Answer the next `times` restore calls with 500 (default 1). */
  rejectNextRestore(times?: number): void;
  /** Effects applied by THIS page's inner runtime since load/restore: the exactly-once evidence. */
  readonly counters: Readonly<Record<ProbeKey, number>>;
  /** Keys with at least one held call still pending. */
  readonly held: ReadonlySet<ProbeKey>;
  /** Number of `probe_bump` calls that have resolved, held or not. */
  readonly resolved: number;
}
export interface CheckpointProbe { graphic: DesignedRuntime; hooks: ProbeHooks }

/** Wrap the real runtime created by `factory` for `probeDocument` (fixtures/designed/checkpoint-probe/document.json). */
export declare function createCheckpointProbe(factory: RuntimeFactory, injection: RuntimeInjection, probeDocument: Document): CheckpointProbe;
