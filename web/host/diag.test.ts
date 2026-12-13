import { describe, expect, it, vi } from 'vitest';
import { Diag, during, formatLoaf, type DiagEnv, type PerformanceEntryLike, type ResourceLike } from './diag';
import { GraphicLoader } from './loader';
import { HostRuntime, type RuntimeAdapters } from './runtime';
import type { Action, HostUp, LoadParams, Timestamp } from './protocol';

const ORIGIN = 1_700_000_000_000;
/** A controllable browser: time, rAF, timers and observers are all driven by the test. */
function fakeEnv(overrides: Partial<DiagEnv> = {}) {
  let t = 1000;
  const lines: string[] = [];
  const rafs: ((t: number) => void)[] = [];
  const timeouts: { cb: () => void; ms: number }[] = [];
  const intervals: { cb: () => void; ms: number }[] = [];
  const observers = new Map<string, (entries: PerformanceEntryLike[]) => void>();
  let mutations: ((n: number) => void) | undefined;
  const resources: ResourceLike[] = [];
  const env: DiagEnv = {
    now: () => t, timeOrigin: ORIGIN, log: (text) => { lines.push(text); },
    requestAnimationFrame: (cb) => { rafs.push(cb); },
    setTimeout: (cb, ms) => { timeouts.push({ cb, ms }); },
    setInterval: (cb, ms) => { intervals.push({ cb, ms }); },
    observe: (type, cb) => { observers.set(type, cb); return type === 'longtask'; },
    observeMutations: (cb) => { mutations = cb; },
    resources: () => resources, animations: () => 2, heapMb: () => 51.6,
    ...overrides,
  };
  return {
    env, lines, resources, observers, timeouts, intervals,
    at: (ms: number) => { t = ms; },
    raf: () => { const due = rafs.splice(0); for (const cb of due) cb(t); },
    mutate: (n: number) => mutations?.(n),
  };
}
const params = (url = '/graphics/pkg/abc/manifest.ograf.json'): LoadParams =>
  ({ graphicUrl: url, data: {}, renderCharacteristics: { resolution: { width: 1920, height: 1080 }, frameRate: 50 }, layer: 3 });
const info = { inst: 'abcdefgh-1234-5678', gen: 2, layer: 3, cued: false, replay: false };

describe('noplayout-diag line grammar (ADR 0177: the contract scripts/k2g-attribute.py parses)', () => {
  it('page on names the channel, role and observer support', () => {
    const f = fakeEnv();
    new Diag(f.env).start('1', 'program');
    expect(f.lines).toEqual(['noplayout-diag page on channel=1 role=program longtask=yes loaf=no']);
  });
  it('load-start and load-end carry the phases, first-raf and the resources of the load interval', () => {
    const f = fakeEnv();
    const d = new Diag(f.env); d.start('1', 'program'); f.lines.length = 0;
    const p = params();
    f.at(1000); d.loadStart(p, info);
    d.begin(p, 'manifest', 1000); d.end(p, 'manifest', 1012.5);
    d.module(p, 'bball-scorebug', 'http://127.0.0.1:1/graphics/pkg/abc/main.js');
    d.begin(p, 'import', 1013); d.end(p, 'import', 1063.25);
    d.begin(p, 'define', 1064); d.end(p, 'define', 1065);
    d.begin(p, 'create', 1065); d.end(p, 'create', 1070);
    d.begin(p, 'graphic-load', 1070);
    f.resources.push({ name: 'http://127.0.0.1:1/graphics/pkg/abc/manifest.ograf.json', startTime: 1001, duration: 9, encodedBodySize: 1024 },
      { name: 'http://127.0.0.1:1/graphics/pkg/abc/main.js', startTime: 1014, duration: 40.04, encodedBodySize: 3072 },
      { name: 'http://127.0.0.1:1/other.js', startTime: 900, duration: 500, encodedBodySize: 99999 });
    f.at(1100); d.end(p, 'graphic-load', 1100); d.loadEnd(p, 200);
    expect(f.lines).toEqual([`noplayout-diag load-start inst=abcdefgh gen=2 layer=3 cued=0 replay=0 @${ORIGIN + 1000}`]);
    f.at(1116.66); f.raf();
    expect(f.lines[1]).toBe('noplayout-diag load-end inst=abcdefgh gen=2 graphic=bball-scorebug status=200 manifest=12.5 import=50.3 import-first=yes'
      + ` define=1.0 create=5.0 graphic-load=30.0 total=100.0 first-raf=+16.7 resources=2/4.0 slowest-resource=/graphics/pkg/abc/main.js:40.0 @${ORIGIN + 1000}`);
    // One line per load: a later rAF or the fallback timer adds nothing.
    f.raf(); f.timeouts.forEach((x) => x.cb());
    expect(f.lines).toHaveLength(2);
  });
  it('a failed load without a rAF still ends, with +none and its status', () => {
    const f = fakeEnv();
    const d = new Diag(f.env); f.lines.length = 0;
    const p = params();
    f.at(1000); d.loadStart(p, { ...info, cued: true, replay: true });
    d.begin(p, 'manifest', 1000);
    f.at(1030); d.loadEnd(p, 500);
    expect(f.lines[0]).toBe(`noplayout-diag load-start inst=abcdefgh gen=2 layer=3 cued=1 replay=1 @${ORIGIN + 1000}`);
    expect(f.timeouts.map((x) => x.ms)).toEqual([2000]);
    f.timeouts[0].cb();
    expect(f.lines[1]).toBe('noplayout-diag load-end inst=abcdefgh gen=2 graphic=- status=500 manifest=30.0 import=0.0 import-first=no define=0.0 create=0.0'
      + ` graphic-load=0.0 total=30.0 first-raf=+none resources=0/0.0 slowest-resource=none @${ORIGIN + 1000}`);
  });
  it('import-first is yes once per main module URL in the page', () => {
    const f = fakeEnv();
    const d = new Diag(f.env); d.start('1', 'program');
    const a = params(); const b = params('/graphics/pkg/abc/manifest.ograf.json');
    d.loadStart(a, info); d.module(a, 'g', 'http://127.0.0.1:1/g/main.js'); d.loadEnd(a, 200);
    d.loadStart(b, { ...info, inst: 'second-instance' }); d.module(b, 'g', 'http://127.0.0.1:1/g/main.js'); d.loadEnd(b, 200);
    f.raf();
    const ends = f.lines.filter((l) => l.includes('load-end'));
    expect(ends[0]).toContain('inst=abcdefgh'); expect(ends[0]).toContain('import-first=yes');
    expect(ends[1]).toContain('inst=second-i'); expect(ends[1]).toContain('import-first=no');
  });
  it('longtask lines attribute the task and list the load phases it overlapped', () => {
    const f = fakeEnv();
    const d = new Diag(f.env); d.start('2', 'program'); f.lines.length = 0;
    const p = params();
    f.at(100); d.loadStart(p, info);
    d.begin(p, 'import', 100); d.end(p, 'import', 400);
    d.begin(p, 'graphic-load', 400); // still open: overlaps everything after 400
    f.lines.length = 0;
    const longtask = f.observers.get('longtask')!;
    longtask([{ startTime: 250, duration: 300, attribution: [{ containerType: 'window', containerName: 'noPlayout renderer' }] },
      { startTime: 20, duration: 60 }]);
    expect(f.lines).toEqual([
      `noplayout-diag longtask dur=300.0 @${ORIGIN + 250} attr=window/noPlayout_renderer during=abcdefgh:import,abcdefgh:graphic-load`,
      `noplayout-diag longtask dur=60.0 @${ORIGIN + 20} attr=none during=none`,
    ]);
  });
  it('during= is the half-open overlap of each kept phase with the entry', () => {
    const records = [{ inst8: 'aaaaaaaa', phases: new Map([['manifest', { start: 0, end: 10 }], ['import', { start: 10, end: 50 }]] as const) },
      { inst8: 'bbbbbbbb', phases: new Map([['first-raf', { start: 45 }]] as const) }];
    expect(during(records, 10, 20)).toBe('aaaaaaaa:import');
    expect(during(records, 5, 10)).toBe('aaaaaaaa:manifest');
    expect(during(records, 50, 60)).toBe('bbbbbbbb:first-raf');
    expect(during(records, 0, 100)).toBe('aaaaaaaa:manifest,aaaaaaaa:import,bbbbbbbb:first-raf');
    expect(during(records, 100, 200)).toBe('bbbbbbbb:first-raf');
  });
  it('loaf lines sum scripts, derive style-layout/render from the frame end and keep the three longest scripts', () => {
    const e: PerformanceEntryLike = { startTime: 500, duration: 320, blockingDuration: 270, renderStart: 780, styleAndLayoutStart: 800,
      scripts: [
        { duration: 10, invokerType: 'event-listener', invoker: 'IMG#x.onload', sourceFunctionName: 'a', sourceURL: 'http://127.0.0.1:1/g/main.js', sourceCharPosition: 10 },
        { duration: 200, invokerType: 'module-script', invoker: 'http://127.0.0.1:1/g/main.js', sourceFunctionName: '', sourceURL: 'http://127.0.0.1:1/g/main.js', sourceCharPosition: 0, forcedStyleAndLayoutDuration: 12.34 },
        { duration: 40, invokerType: 'user-callback', invoker: 'FrameRequestCallback', sourceFunctionName: 'frame', sourceURL: 'http://127.0.0.1:1/host/ograf-host.js', sourceCharPosition: 777 },
        { duration: 30, invokerType: 'promise-resolve', invoker: 'Promise then', sourceFunctionName: 'load', sourceURL: '', sourceCharPosition: 5 },
      ] };
    expect(formatLoaf(e, (t) => ORIGIN + t, 'none')).toBe(`noplayout-diag loaf dur=320.0 blocking=270.0 @${ORIGIN + 500} script=280.0 style-layout=20.0 render=40.0`
      + ' scripts=module-script:http://127.0.0.1:1/g/main.js|-|/g/main.js:0=200.0(fl 12.3);user-callback:FrameRequestCallback|frame|/host/ograf-host.js:777=40.0(fl 0.0);'
      + 'promise-resolve:Promise_then|load|-:5=30.0(fl 0.0) during=none');
    expect(formatLoaf({ startTime: 1, duration: 60 }, (t) => t, 'x:import')).toBe('noplayout-diag loaf dur=60.0 blocking=0.0 @1 script=0.0 style-layout=0.0 render=0.0 scripts=none during=x:import');
  });
  it('cadence counts the diag rAFs, their widest gap, mutated frames, mutations and long tasks per 10 s window', () => {
    const f = fakeEnv();
    const d = new Diag(f.env); d.start('1', 'program'); f.lines.length = 0;
    expect(f.intervals.map((x) => x.ms)).toEqual([10000]);
    f.at(1000); f.raf(); f.mutate(3); f.mutate(2); f.at(1100); f.raf(); f.at(1116); f.raf();
    f.observers.get('longtask')!([{ startTime: 1000, duration: 75 }]);
    f.lines.length = 0;
    f.at(11000); f.intervals[0].cb();
    expect(f.lines).toEqual([`noplayout-diag cadence window=10 rafs=3 raf-max-gap=100.0 mutated-frames=1 mutations=5 animations=2 longtasks=1 longtask-ms=75.0 heap-mb=52 @${ORIGIN + 11000}`]);
    f.at(21000); f.intervals[0].cb();
    expect(f.lines[1]).toBe(`noplayout-diag cadence window=10 rafs=0 raf-max-gap=0.0 mutated-frames=0 mutations=0 animations=2 longtasks=0 longtask-ms=0.0 heap-mb=52 @${ORIGIN + 21000}`);
    f.lines.length = 0;
    const g = fakeEnv({ heapMb: () => undefined }); new Diag(g.env).start('1', 'program'); g.intervals[0].cb();
    expect(g.lines[1]).toContain('heap-mb=na');
  });
});

/** The runtime/loader pair with fake DOM and network adapters, with or without a diag. */
const ts = (us = 0): Timestamp => ({ utcUs: 1000000 + us, mono: { run: 'run', us } });
class Element {
  style: Record<string, string> = {}; dataset: Record<string, string> = {}; children: Element[] = []; parent?: Element;
  appendChild(e: Element) { e.parent = this; this.children.push(e); return e; }
  remove() { if (this.parent) this.parent.children = this.parent.children.filter((e) => e !== this); }
}
class FakeGraphic extends Element {
  load = vi.fn(async () => ({ statusCode: 200 })); dispose = vi.fn(async () => undefined);
  playAction = vi.fn(); stopAction = vi.fn(); updateAction = vi.fn(); customAction = vi.fn();
}
function pair(diag?: Diag) {
  const tags = new Map<string, typeof FakeGraphic>();
  const registry = { get: (name: string) => tags.get(name), define: (name: string, ctor: typeof FakeGraphic) => { tags.set(name, ctor); } };
  const document = { createElement: (name: string) => { const ctor = tags.get(name); return ctor ? new ctor() : new Element(); } };
  const fetchManifest = vi.fn(async () => ({ id: 'test-graphic', main: 'main.js', supportsRealTime: true }));
  const importModule = vi.fn(async () => ({ default: FakeGraphic as unknown as CustomElementConstructor }));
  const loader = new GraphicLoader({ document: document as unknown as Document, registry: registry as unknown as CustomElementRegistry,
    stage: new Element() as unknown as HTMLElement, baseUrl: 'http://127.0.0.1:1/host/', fetchManifest, importModule, diag });
  const sent: HostUp[] = [];
  const adapters: RuntimeAdapters = { send: (m) => sent.push(m), create: (p) => loader.create(p), now: () => performance.now(), diag };
  return { host: new HostRuntime(adapters), sent, fetchManifest, importModule };
}
const loadAction = (seq = 1, instanceId = 'instance-0001'): Action => ({ type: 'Action', revision: seq, seq, ts: ts(seq), instanceId, generation: 1, method: 'load',
  params: { graphicUrl: '/graphics/pkg/abc/manifest.ograf.json', data: {}, renderCharacteristics: { resolution: { width: 1920, height: 1080 }, frameRate: 50 }, layer: 4 } });
const settle = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };

describe('diag wiring in the runtime and loader', () => {
  it('knob off: with no diag attached neither the runtime nor the loader logs or calls anything diagnostic', async () => {
    const info = vi.spyOn(console, 'info').mockImplementation(() => {});
    try {
      const { host, sent } = pair();
      host.receive(loadAction()); await settle();
      expect(sent.filter((m) => m.type === 'Result')).toEqual([expect.objectContaining({ seq: 1, statusCode: 200 })]);
      expect(info.mock.calls.filter((c) => String(c[0]).startsWith('noplayout-diag'))).toEqual([]);
    } finally { info.mockRestore(); }
  });
  it('knob on: one load produces load-start, then load-end after the next diag rAF, with every phase timed', async () => {
    const f = fakeEnv();
    const d = new Diag(f.env); d.start('1', 'program');
    const { host, sent } = pair(d);
    host.receive(loadAction()); await settle();
    expect(sent.filter((m) => m.type === 'Result')).toHaveLength(1);
    expect(f.lines[1]).toMatch(/^noplayout-diag load-start inst=instance gen=1 layer=4 cued=0 replay=0 @\d+$/);
    expect(f.lines).toHaveLength(2);
    f.raf();
    expect(f.lines[2]).toMatch(/^noplayout-diag load-end inst=instance gen=1 graphic=test-graphic status=200 manifest=[\d.]+ import=[\d.]+ import-first=yes define=[\d.]+ create=[\d.]+ graphic-load=[\d.]+ total=[\d.]+ first-raf=\+[\d.]+ resources=0\/0\.0 slowest-resource=none @\d+$/);
    // The same module again, as a second instance: import-first=no.
    host.receive(loadAction(2, 'instance-0002')); await settle(); f.raf();
    expect(f.lines[4]).toContain('import-first=no');
  });
  it('a failing hook logs noplayout-diag error once and the load still completes', async () => {
    const f = fakeEnv({ resources: () => { throw new Error('resource timing exploded'); } });
    const d = new Diag(f.env); d.start('1', 'program');
    const { host, sent } = pair(d);
    host.receive(loadAction()); await settle(); f.raf();
    expect(sent.filter((m) => m.type === 'Result')).toEqual([expect.objectContaining({ seq: 1, statusCode: 200 })]);
    expect(f.lines.filter((l) => l.startsWith('noplayout-diag error'))).toEqual(['noplayout-diag error resource timing exploded']);
    host.receive(loadAction(2, 'instance-0002')); await settle(); f.raf();
    expect(sent.filter((m) => m.type === 'Result')).toHaveLength(2);
    expect(f.lines.filter((l) => l.startsWith('noplayout-diag error'))).toHaveLength(1);
    // The rAF loop survives the failure too.
    f.raf(); f.raf();
    expect(f.lines.filter((l) => l.startsWith('noplayout-diag load-start'))).toHaveLength(2);
  });
});
