import type { LoadParams } from './protocol';

/**
 * Renderer first-load diagnostics (ADR 0178, D-057): observation and `console.info` lines only.
 * Nothing here runs until `window.noplayoutDiag()` is called (the renderer calls it on the
 * program page when `NOPLAYOUT_RENDERER_DIAG` is on); before that the runtime and loader hold
 * `diag: undefined` and skip every hook. Every line starts with `noplayout-diag `; the renderer
 * forwards them to its stderr, where `scripts/k2g-attribute.py` reads them beside its own
 * probe accounting. The line grammar below is that script's contract.
 *
 * Clocks: `@<epoch>` is `Math.round(performance.timeOrigin + t)` (the page's wall clock, ms).
 * Phase intervals are `performance.now()` values, the time base `PerformanceEntry` uses, so
 * `during=` overlaps are computed in one clock.
 */
export type LoadPhase = 'manifest' | 'import' | 'define' | 'create' | 'graphic-load';
const PHASES: readonly (LoadPhase | 'first-raf')[] = ['manifest', 'import', 'define', 'create', 'graphic-load', 'first-raf'];
/** How many finished loads keep their phase intervals for `during=`. */
export const KEPT_LOADS = 32;
/** A load-end waits this long for a rAF after `graphic.load()` settled, then reports `+none`. */
const FIRST_RAF_WAIT_MS = 2000;
const CADENCE_WINDOW_S = 10;
export const PREFIX = 'noplayout-diag ';

export interface LoadInfo { inst: string; gen: number; layer: number; cued: boolean; replay: boolean }
/**
 * The hooks `HostRuntime` and `GraphicLoader` call when a diag is attached. A load is keyed by
 * its `LoadParams` object: the runtime hands the same object to `create(p)`, so the loader's
 * phases land on the runtime's record without the loader knowing the instance.
 */
export interface LoadDiag {
  loadStart(params: LoadParams, info: LoadInfo): void;
  /** The manifest id (or the main module's basename) and the main module URL, before import. */
  module(params: LoadParams, graphic: string, mainUrl: string): void;
  begin(params: LoadParams, phase: LoadPhase, at: number): void;
  end(params: LoadParams, phase: LoadPhase, at: number): void;
  /** `graphic.load()` settled (or the load failed/retired) with this status code. */
  loadEnd(params: LoadParams, statusCode: number): void;
}

/** What the browser gives the diag; injected so tests run in node. */
export interface DiagEnv {
  now(): number;
  timeOrigin: number;
  log(text: string): void;
  requestAnimationFrame(cb: (t: number) => void): void;
  setTimeout(cb: () => void, ms: number): void;
  setInterval(cb: () => void, ms: number): void;
  /** Observe `type` with `buffered: true`; `false` when the browser does not support it. */
  observe(type: 'longtask' | 'long-animation-frame', cb: (entries: PerformanceEntryLike[]) => void): boolean;
  /** Mutation records on the stage (subtree, childList, attributes, characterData). */
  observeMutations(cb: (records: number) => void): void;
  resources(): ResourceLike[];
  animations(): number;
  heapMb(): number | undefined;
}
export interface PerformanceEntryLike {
  startTime: number; duration: number; name?: string;
  attribution?: { containerType?: string; containerName?: string; containerId?: string; containerSrc?: string }[];
  blockingDuration?: number; renderStart?: number; styleAndLayoutStart?: number;
  scripts?: ScriptLike[];
}
export interface ScriptLike {
  duration: number; invokerType?: string; invoker?: string; sourceFunctionName?: string;
  sourceURL?: string; sourceCharPosition?: number; forcedStyleAndLayoutDuration?: number;
}
export interface ResourceLike { name: string; startTime: number; duration: number; encodedBodySize?: number }

interface Interval { start: number; end?: number }
interface LoadRecord {
  params: LoadParams; inst8: string; gen: number; layer: number; cued: boolean; replay: boolean;
  start: number; graphic?: string; importFirst?: boolean;
  phases: Map<LoadPhase | 'first-raf', Interval>;
  endAt?: number; status?: number; emitted: boolean;
}

export const ms = (n: number) => (Number.isFinite(n) ? Math.max(0, n) : 0).toFixed(1);
export const token = (s: string) => (s || '-').replace(/\s+/g, '_');
/** Path only: never the origin (no hostnames in logs). */
export function pathOf(url: string | undefined): string {
  if (!url) return '-';
  try { return new URL(url).pathname || '/'; } catch { return token(url); }
}
/** An invoker is a URL for classic/module scripts and a name otherwise: strip the origin when it is one. */
const invokerOf = (s: string | undefined) => (s && /^[a-z]+:\/\//i.test(s) ? pathOf(s) : token(s ?? '-'));
const overlaps = (a: Interval, b: Interval) => a.start < (b.end ?? Infinity) && b.start < (a.end ?? Infinity);

/** `<inst8>:<phase>` for every kept load phase overlapping [start, end], or `none`. */
export function during(records: Iterable<Pick<LoadRecord, 'inst8' | 'phases'>>, start: number, end: number): string {
  const hits: string[] = [];
  for (const r of records) for (const phase of PHASES) {
    const i = r.phases.get(phase);
    if (i && overlaps(i, { start, end })) hits.push(`${r.inst8}:${phase}`);
  }
  return hits.length ? hits.join(',') : 'none';
}

export function formatLongTask(e: PerformanceEntryLike, epoch: (t: number) => number, duringList: string): string {
  const a = e.attribution?.[0];
  const attr = a ? `${token(a.containerType ?? '-')}/${token(a.containerName || a.containerId || a.containerSrc || '-')}` : 'none';
  return `${PREFIX}longtask dur=${ms(e.duration)} @${epoch(e.startTime)} attr=${attr} during=${duringList}`;
}

export function formatLoaf(e: PerformanceEntryLike, epoch: (t: number) => number, duringList: string): string {
  const end = e.startTime + e.duration;
  const scripts = [...(e.scripts ?? [])].sort((x, y) => y.duration - x.duration).slice(0, 3);
  const script = (e.scripts ?? []).reduce((sum, s) => sum + s.duration, 0);
  const items = scripts.map((s) =>
    `${token(s.invokerType ?? '-')}:${invokerOf(s.invoker)}|${token(s.sourceFunctionName || '-')}|${pathOf(s.sourceURL)}:${s.sourceCharPosition ?? 0}=${ms(s.duration)}(fl ${ms(s.forcedStyleAndLayoutDuration ?? 0)})`);
  return `${PREFIX}loaf dur=${ms(e.duration)} blocking=${ms(e.blockingDuration ?? 0)} @${epoch(e.startTime)} script=${ms(script)}`
    + ` style-layout=${ms(e.styleAndLayoutStart ? end - e.styleAndLayoutStart : 0)} render=${ms(e.renderStart ? end - e.renderStart : 0)}`
    + ` scripts=${items.length ? items.join(';') : 'none'} during=${duringList}`;
}

export interface Cadence { rafs: number; rafMaxGap: number; mutatedFrames: number; mutations: number; longtasks: number; longtaskMs: number }
export function formatCadence(c: Cadence, animations: number, heapMb: number | undefined, epochEnd: number): string {
  return `${PREFIX}cadence window=${CADENCE_WINDOW_S} rafs=${c.rafs} raf-max-gap=${ms(c.rafMaxGap)} mutated-frames=${c.mutatedFrames}`
    + ` mutations=${c.mutations} animations=${animations} longtasks=${c.longtasks} longtask-ms=${ms(c.longtaskMs)}`
    + ` heap-mb=${heapMb === undefined ? 'na' : Math.round(heapMb)} @${epochEnd}`;
}

const length = (i: Interval | undefined, fallbackEnd: number) => i ? (i.end ?? fallbackEnd) - i.start : 0;

export function formatLoadEnd(r: LoadRecord, resources: ResourceLike[], epoch: (t: number) => number): string {
  const endAt = r.endAt ?? r.start;
  const inWindow = resources.filter((x) => x.startTime >= r.start && x.startTime <= endAt);
  const kib = inWindow.reduce((sum, x) => sum + (x.encodedBodySize ?? 0), 0) / 1024;
  const slowest = inWindow.reduce<ResourceLike | undefined>((best, x) => (!best || x.duration > best.duration ? x : best), undefined);
  const raf = r.phases.get('first-raf');
  const firstRaf = raf?.end === undefined ? 'none' : ms(raf.end - raf.start);
  return `${PREFIX}load-end inst=${r.inst8} gen=${r.gen} graphic=${token(r.graphic ?? '-')} status=${r.status ?? 0}`
    + ` manifest=${ms(length(r.phases.get('manifest'), endAt))} import=${ms(length(r.phases.get('import'), endAt))}`
    + ` import-first=${r.importFirst ? 'yes' : 'no'} define=${ms(length(r.phases.get('define'), endAt))}`
    + ` create=${ms(length(r.phases.get('create'), endAt))} graphic-load=${ms(length(r.phases.get('graphic-load'), endAt))}`
    + ` total=${ms(endAt - r.start)} first-raf=+${firstRaf} resources=${inWindow.length}/${kib.toFixed(1)}`
    + ` slowest-resource=${slowest ? `${pathOf(slowest.name)}:${ms(slowest.duration)}` : 'none'} @${epoch(r.start)}`;
}

/**
 * The page-side diagnostics. Every public hook is guarded: the first failure logs
 * `noplayout-diag error <message>` once, later failures are silent, and the host runtime never
 * sees an exception from here.
 */
export class Diag implements LoadDiag {
  private readonly records: LoadRecord[] = [];
  private readonly byParams = new WeakMap<LoadParams, LoadRecord>();
  private readonly imported = new Set<string>();
  private readonly awaitingRaf: LoadRecord[] = [];
  private cadence: Cadence = { rafs: 0, rafMaxGap: 0, mutatedFrames: 0, mutations: 0, longtasks: 0, longtaskMs: 0 };
  private dirty = false;
  private lastRaf?: number;
  private errored = false;
  private started = false;

  constructor(private readonly env: DiagEnv) {}

  private epoch = (t: number) => Math.round(this.env.timeOrigin + t);
  private guard(work: () => void): void {
    try { work(); } catch (e) {
      if (this.errored) return;
      this.errored = true;
      try { this.env.log(`${PREFIX}error ${e instanceof Error ? e.message : String(e)}`); } catch { /* nothing left to do */ }
    }
  }

  /** Idempotent: observers, the diag rAF loop, the mutation observer and the 10 s cadence. */
  start(channel: string, role: string): void {
    if (this.started) return;
    this.started = true;
    this.guard(() => {
      const longtask = this.env.observe('longtask', (entries) => this.guard(() => this.longTasks(entries)));
      const loaf = this.env.observe('long-animation-frame', (entries) => this.guard(() => this.loafs(entries)));
      this.env.log(`${PREFIX}page on channel=${token(channel)} role=${token(role)} longtask=${longtask ? 'yes' : 'no'} loaf=${loaf ? 'yes' : 'no'}`);
    });
    this.guard(() => this.env.observeMutations((n) => { this.dirty = true; this.cadence.mutations += n; }));
    this.guard(() => this.env.requestAnimationFrame((t) => this.frame(t)));
    this.guard(() => this.env.setInterval(() => this.guard(() => this.emitCadence()), CADENCE_WINDOW_S * 1000));
  }

  loadStart(params: LoadParams, info: LoadInfo): void {
    this.guard(() => {
      const now = this.env.now();
      const r: LoadRecord = { params, inst8: info.inst.slice(0, 8), gen: info.gen, layer: info.layer, cued: info.cued,
        replay: info.replay, start: now, phases: new Map(), emitted: false };
      this.byParams.set(params, r);
      this.records.push(r);
      while (this.records.length > KEPT_LOADS) this.records.shift();
      this.env.log(`${PREFIX}load-start inst=${r.inst8} gen=${r.gen} layer=${r.layer} cued=${r.cued ? 1 : 0} replay=${r.replay ? 1 : 0} @${this.epoch(now)}`);
    });
  }
  module(params: LoadParams, graphic: string, mainUrl: string): void {
    this.guard(() => {
      const r = this.byParams.get(params);
      if (!r) return;
      r.graphic = graphic;
      r.importFirst = !this.imported.has(mainUrl);
      this.imported.add(mainUrl);
    });
  }
  begin(params: LoadParams, phase: LoadPhase, at: number): void {
    this.guard(() => { this.byParams.get(params)?.phases.set(phase, { start: at }); });
  }
  end(params: LoadParams, phase: LoadPhase, at: number): void {
    this.guard(() => { const i = this.byParams.get(params)?.phases.get(phase); if (i) i.end = at; });
  }
  loadEnd(params: LoadParams, statusCode: number): void {
    this.guard(() => {
      const r = this.byParams.get(params);
      if (!r || r.endAt !== undefined) return;
      const now = this.env.now();
      for (const i of r.phases.values()) if (i.end === undefined) i.end = now;
      r.endAt = now; r.status = statusCode;
      r.phases.set('first-raf', { start: now });
      this.awaitingRaf.push(r);
      this.env.setTimeout(() => this.guard(() => {
        if (r.emitted) return;
        // No rAF came: the interval stays open for `during=` and the line says `+none`.
        this.emitLoadEnd(r);
      }), FIRST_RAF_WAIT_MS);
    });
  }

  private emitLoadEnd(r: LoadRecord): void {
    if (r.emitted) return;
    r.emitted = true;
    const at = this.awaitingRaf.indexOf(r);
    if (at >= 0) this.awaitingRaf.splice(at, 1);
    this.env.log(formatLoadEnd(r, this.env.resources(), this.epoch));
  }
  private frame(_t: number): void {
    this.guard(() => {
      const now = this.env.now();
      this.cadence.rafs++;
      if (this.lastRaf !== undefined) this.cadence.rafMaxGap = Math.max(this.cadence.rafMaxGap, now - this.lastRaf);
      this.lastRaf = now;
      if (this.dirty) { this.dirty = false; this.cadence.mutatedFrames++; }
      for (const r of this.awaitingRaf.splice(0)) {
        const raf = r.phases.get('first-raf');
        if (raf) raf.end = now;
        this.emitLoadEnd(r);
      }
    });
    this.guard(() => this.env.requestAnimationFrame((t) => this.frame(t)));
  }
  private longTasks(entries: PerformanceEntryLike[]): void {
    for (const e of entries) {
      this.cadence.longtasks++; this.cadence.longtaskMs += e.duration;
      this.env.log(formatLongTask(e, this.epoch, during(this.records, e.startTime, e.startTime + e.duration)));
    }
  }
  private loafs(entries: PerformanceEntryLike[]): void {
    for (const e of entries) this.env.log(formatLoaf(e, this.epoch, during(this.records, e.startTime, e.startTime + e.duration)));
  }
  private emitCadence(): void {
    const c = this.cadence;
    this.cadence = { rafs: 0, rafMaxGap: 0, mutatedFrames: 0, mutations: 0, longtasks: 0, longtaskMs: 0 };
    this.env.log(formatCadence(c, this.env.animations(), this.env.heapMb(), this.epoch(this.env.now())));
  }
}

/** The real browser's `DiagEnv` for the stage element. */
export function browserEnv(stage: Node): DiagEnv {
  const perf = performance as Performance & { memory?: { usedJSHeapSize?: number } };
  return {
    now: () => performance.now(),
    timeOrigin: performance.timeOrigin,
    log: (text) => console.info(text),
    requestAnimationFrame: (cb) => { requestAnimationFrame(cb); },
    setTimeout: (cb, ms) => { setTimeout(cb, ms); },
    setInterval: (cb, ms) => { setInterval(cb, ms); },
    observe(type, cb) {
      if (typeof PerformanceObserver === 'undefined' || !PerformanceObserver.supportedEntryTypes?.includes(type)) return false;
      new PerformanceObserver((list) => cb(list.getEntries() as unknown as PerformanceEntryLike[])).observe({ type, buffered: true });
      return true;
    },
    observeMutations(cb) {
      new MutationObserver((records) => cb(records.length)).observe(stage, { subtree: true, childList: true, attributes: true, characterData: true });
    },
    resources: () => performance.getEntriesByType('resource') as unknown as ResourceLike[],
    animations: () => document.getAnimations().length,
    heapMb: () => (perf.memory?.usedJSHeapSize === undefined ? undefined : perf.memory.usedJSHeapSize / 1048576),
  };
}

/** Start the diagnostics on this page (idempotent per returned instance). */
export function startDiag(channel: string, role: string, stage: Node): Diag {
  try { performance.setResourceTimingBufferSize(2000); } catch { /* reported by the first guarded failure, if any */ }
  const diag = new Diag(browserEnv(stage));
  diag.start(channel, role);
  return diag;
}
