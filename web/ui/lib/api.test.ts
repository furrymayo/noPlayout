// ADR 0129 (ADR-B+C): problem → behaviour table: `held` retried once after Retry-After, `busy`
// runs the restore hook, `notFound` on a Take ID route is the zone's red state, `invalid`
// carries field paths, 202 is success with `accepted`, no answer / 503 starting are the
// engine states, the token header and `If-Match` are set, 2xx bodies parse.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  ApiError,
  authHeaders,
  behaviourFor,
  call,
  configureApi,
  kindForStatus,
  problemFromResponse,
  resetApi,
  revFromEtag,
} from './api.ts';

interface Call {
  url: string;
  init: RequestInit;
}

function fakeFetch(answers: Array<() => Response | Error>) {
  const calls: Call[] = [];
  const fetch = async (url: string | URL | Request, init?: RequestInit): Promise<Response> => {
    calls.push({ url: String(url), init: init ?? {} });
    const next = answers.shift();
    if (!next) throw new Error('no more answers');
    const a = next();
    if (a instanceof Error) throw a;
    return a;
  };
  return { fetch: fetch as typeof globalThis.fetch, calls };
}

const problem = (status: number, body: Record<string, unknown>, headers: Record<string, string> = {}) => () =>
  new Response(JSON.stringify({ type: 'about:blank', status, ...body }), {
    status,
    headers: { 'content-type': 'application/problem+json', ...headers },
  });
const json = (status: number, body: unknown, headers: Record<string, string> = {}) => () =>
  new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json', ...headers } });

beforeEach(() => resetApi());
afterEach(() => resetApi());

describe('problemFromResponse', () => {
  const H = (h: Record<string, string> = {}) => ({ get: (n: string) => h[n.toLowerCase()] ?? null });

  it('reads title, kind, errors, detail, extras and Retry-After', () => {
    const e = problemFromResponse(
      'itemAction',
      422,
      H({ 'retry-after': '1' }),
      { title: 'Check the highlighted fields.', status: 422, kind: 'invalid', errors: [{ path: '/points', message: 'Use a number from -3 to 3.' }], options: ['x'] },
    );
    expect(e).toBeInstanceOf(ApiError);
    expect(e.title).toBe('Check the highlighted fields.');
    expect(e.kind).toBe('invalid');
    expect(e.fieldError('/points')).toBe('Use a number from -3 to 3.');
    expect(e.fieldError('/other')).toBeNull();
    expect(e.problem.options).toEqual(['x']);
    expect(e.retryAfter).toBe(1);
  });

  it('a settings problem (no kind) maps by status; detail is kept', () => {
    const e = problemFromResponse('settingsPut', 409, H(), { title: 'Check your settings.', status: 409, detail: 'Changed elsewhere.' });
    expect(e.kind).toBe('conflict');
    expect(e.detail).toBe('Changed elsewhere.');
    expect(problemFromResponse('settingsPut', 428, H(), { title: 'Check your settings.', status: 428 }).kind).toBe('preconditionRequired');
    expect(problemFromResponse('settingsPut', 503, H(), { title: 'Check your settings.', status: 503, step: 'x' }).kind).toBe('unavailable');
  });

  it('503 with the starting title is the starting state', () => {
    const e = problemFromResponse('playout', 503, H(), { title: 'noPlayout is still starting. Try again in a moment.', status: 503 });
    expect(e.kind).toBe('starting');
    expect(behaviourFor(e)).toBe('engine');
  });

  it('a non-problem body never shows raw text or a status code', () => {
    const e = problemFromResponse('health', 502, H(), '<html>Bad gateway</html>');
    expect(e.kind).toBe('failed');
    expect(e.title).not.toContain('502');
    expect(e.title).not.toContain('html');
    expect(problemFromResponse('libraryImport', 413, H(), null).title).toBe('The request is too large.');
  });
});

describe('kindForStatus', () => {
  it('is the one status table', () => {
    expect([404, 409, 413, 422, 428, 500, 503, 400].map((s) => kindForStatus(s))).toEqual([
      'notFound',
      'conflict',
      'tooLarge',
      'invalid',
      'preconditionRequired',
      'failed',
      'unavailable',
      'http',
    ]);
  });
});

describe('behaviourFor', () => {
  const err = (kind: ApiError['kind'], route = 'rundownTake', errors: ApiError['errors'] = []) =>
    new ApiError({ route, status: 409, title: 't', kind, errors });

  it.each([
    ['held', 'rundownTake', 'retry'],
    ['busy', 'rundownTake', 'restorePrompt'],
    ['notFound', 'takeidCue', 'takeIdUnknown'],
    ['notFound', 'takeidTake', 'takeIdUnknown'],
    ['notFound', 'itemCue', 'inline'],
    ['conflict', 'rundownTake', 'inline'],
    ['notOnAir', 'itemAction', 'inline'],
    ['unreachable', 'rundownTake', 'engine'],
    ['stopped', 'rundownTake', 'engine'],
    ['starting', 'rundownTake', 'engine'],
    ['failed', 'rundownTake', 'inline'],
  ] as const)('%s on %s → %s', (kind, route, expected) => {
    expect(behaviourFor(err(kind, route))).toBe(expected);
  });

  it('invalid is inline without errors and fields with them', () => {
    expect(behaviourFor(err('invalid'))).toBe('inline');
    expect(behaviourFor(err('invalid', 'itemAction', [{ path: '/points', message: 'm' }]))).toBe('fields');
  });
});

describe('call', () => {
  it('sends the launch token header, parses JSON and reports 202 as accepted', async () => {
    const f = fakeFetch([json(202, { itemId: 'a', play: { renderer: 'restarting' } })]);
    configureApi({ origin: () => 'http://127.0.0.1:8686', token: () => 'tok', fetch: f.fetch });
    const r = await call<{ itemId: string }>('rundownTake', { body: { selector: { by: 'selected' } } });
    expect(r.accepted).toBe(true);
    expect(r.status).toBe(202);
    expect(r.body.itemId).toBe('a');
    expect(f.calls[0]?.url).toBe('http://127.0.0.1:8686/api/v1/rundown/take');
    expect(f.calls[0]?.init.method).toBe('POST');
    const headers = f.calls[0]?.init.headers as Record<string, string>;
    expect(headers['x-noplayout-token']).toBe('tok');
    expect(headers['content-type']).toBe('application/json');
    expect(f.calls[0]?.init.body).toBe('{"selector":{"by":"selected"}}');
  });

  it('uses the access token as a bearer when there is no launch token', () => {
    configureApi({ token: () => null, accessToken: () => 'abc' });
    expect(authHeaders()).toEqual({ authorization: 'Bearer abc' });
    configureApi({ token: () => 'launch' });
    expect(authHeaders()).toEqual({ 'x-noplayout-token': 'launch' });
  });

  it('fills path parameters and the query, and returns the ETag', async () => {
    const f = fakeFetch([json(200, { document: {}, rev: 7, status: {} }, { etag: '"7"' })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    const r = await call('settingsGet');
    expect(revFromEtag(r.etag)).toBe(7);
    const g = fakeFetch([json(200, {})]);
    configureApi({ fetch: g.fetch });
    await call('itemAction', { params: { itemId: 'a b', actionId: 'go' }, query: { confirmRestart: 1 } });
    expect(g.calls[0]?.url).toBe('http://e/api/v1/rundown/items/a%20b/action/go?confirmRestart=1');
  });

  it('sets If-Match quoted for settings writes', async () => {
    const f = fakeFetch([json(200, { rev: 8, warnings: [] })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    await call('settingsPut', { body: {}, ifMatch: 7 });
    expect((f.calls[0]?.init.headers as Record<string, string>)['if-match']).toBe('"7"');
    expect(f.calls[0]?.init.method).toBe('PUT');
  });

  it('held → one retry after Retry-After, then the problem', async () => {
    const slept: number[] = [];
    const f = fakeFetch([
      problem(409, { title: 'Settings for Main are being applied. Try again in a moment.', kind: 'held' }, { 'retry-after': '1' }),
      json(200, { ok: true }),
    ]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch, sleep: async (ms) => void slept.push(ms) });
    // D4: the retry contract remains for idempotent reads, not transport.
    const r = await call('settingsGet');
    expect(r.body).toEqual({ ok: true });
    expect(slept).toEqual([1000]);
    expect(f.calls).toHaveLength(2);

    const g = fakeFetch([
      problem(409, { title: 'held', kind: 'held' }),
      problem(409, { title: 'held', kind: 'held' }),
      problem(409, { title: 'held', kind: 'held' }),
    ]);
    configureApi({ fetch: g.fetch });
    await expect(call('settingsGet')).rejects.toMatchObject({ kind: 'held' });
    expect(g.calls).toHaveLength(2);
  });

  it('busy → the restore hook runs and the problem is thrown', async () => {
    const seen: string[] = [];
    const f = fakeFetch([problem(409, { title: "Answer the restore prompt on noPlayout's screen first.", kind: 'busy' })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch, onBusy: (e) => seen.push(e.title) });
    await expect(call('rundownTake')).rejects.toMatchObject({ kind: 'busy' });
    expect(seen).toEqual(["Answer the restore prompt on noPlayout's screen first."]);
  });

  it('notFound on a Take ID route is the red zone, with the engine title verbatim', async () => {
    const f = fakeFetch([problem(404, { title: 'No item 47 in this show', kind: 'notFound' })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    const e = await call('takeidCue', { params: { n: 47 } }).catch((x: ApiError) => x);
    expect(e).toBeInstanceOf(ApiError);
    expect(behaviourFor(e as ApiError)).toBe('takeIdUnknown');
    expect((e as ApiError).title).toBe('No item 47 in this show');
  });

  it('invalid → field paths', async () => {
    const f = fakeFetch([problem(422, { title: 'Check the highlighted fields.', kind: 'invalid', errors: [{ path: '/points', message: 'Use a number from -3 to 3.' }] })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    const e = (await call('itemAction', { params: { itemId: 'a', actionId: 'addPoints' }, body: { points: 9 } }).catch((x: ApiError) => x)) as ApiError;
    expect(behaviourFor(e)).toBe('fields');
    expect(e.fieldError('/points')).toBe('Use a number from -3 to 3.');
  });

  it('no origin → stopped; fetch failure → unreachable', async () => {
    configureApi({ origin: () => null });
    await expect(call('health')).rejects.toMatchObject({ kind: 'stopped', status: 0 });
    const f = fakeFetch([() => new TypeError('Failed to fetch')]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    await expect(call('health')).rejects.toMatchObject({ kind: 'unreachable', title: "noPlayout didn't answer in time. Try again." });
  });

  it('a FormData body is sent without a JSON content type', async () => {
    const f = fakeFetch([json(200, { id: 'g' })]);
    configureApi({ origin: () => 'http://e', fetch: f.fetch });
    const fd = new FormData();
    fd.set('file', new Blob([new Uint8Array([1])]), 'x.zip');
    await call('libraryImport', { body: fd });
    const headers = f.calls[0]?.init.headers as Record<string, string>;
    expect(headers['content-type']).toBeUndefined();
    expect(f.calls[0]?.init.body).toBe(fd);
  });
});
