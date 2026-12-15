// The HTTP client (ADR 0129 / ADR-C): one `call()` over the `routes.ts` table, the token
// header, `application/problem+json` → `ApiError {status, title, kind, errors, problem}`,
// 202 as success with `accepted`, safe reads/guarded field edits retried once on `held`, `busy` handed to the
// restore-prompt hook. Nothing here matches message text: behaviour follows `kind` and status.

import { routeTemplate, type PathParams, type Query, type ApiRouteKey as CallableRouteKey, routeUrl } from './routes.ts';
import type { ErrorKind, FieldError } from './types.ts';
import { variables } from './variables.svelte.ts';
import { errors as W } from '../wording/errors.ts';
import { clearHeldStatus, showHeldStatus } from './transport-status.svelte.ts';
import { store, channelName } from './store.svelte.ts';
import type { SelectorBody } from './types.ts';
import type { VariableView, VariableDraft, VariablePatch, VariablesResponse, VariableAdded, VariableDeleted, ItemLinkBody, HiddenActionsBody, Change } from './types.ts';

// Frozen S1 clients. Mutations are never automatically replayed by the held-retry policy.
export const getVariables = () => call<VariablesResponse>('variablesGet');
export const createVariable = (body: VariableDraft) => call<VariableView>('variablesCreate', { body });
export const updateVariable = (remoteName: string, body: VariablePatch) => call<VariableView>('variablesUpdate', { params: { remoteName }, body });
export const deleteVariable = (remoteName: string) => call<VariableDeleted>('variablesDelete', { params: { remoteName } });
export const setVariable = (remoteName: string, value: number | string | boolean | { ms: number }) => call<VariableView>('variablesSet', { params: { remoteName }, body: { value } });
export const addVariable = (remoteName: string, by: number) => call<VariableAdded>('variablesAdd', { params: { remoteName }, body: { by } });
export const startVariable = (remoteName: string) => call<VariableView>('variablesStart', { params: { remoteName } });
export const stopVariable = (remoteName: string) => call<VariableView>('variablesStop', { params: { remoteName } });
export const resetVariable = (remoteName: string, to = 0) => call<VariableView>('variablesReset', { params: { remoteName }, body: { to } });
export const resetAllVariables = () => call<VariablesResponse>('variablesResetAll');
/** Linked-field and hidden-action edits (ADR 0174). fieldKey is encoded once by routes.ts. */
export const putItemLink = (itemId: string, fieldKey: string, body: ItemLinkBody) => call<Change>('itemLinkPut', { params: { itemId, fieldKey }, body });
export const deleteItemLink = (itemId: string, fieldKey: string) => call<Change>('itemLinkDelete', { params: { itemId, fieldKey } });
export const putHiddenActions = (itemId: string, body: HiddenActionsBody) => call<Change>('itemHiddenActions', { params: { itemId }, body });

/** Playout actions share the one held-refusal line, without a second toast (D4/F2). */
export const TRANSPORT_ROUTES: ReadonlySet<string> = new Set<CallableRouteKey>([
  'rundownTake', 'rundownTakeAndAdvance', 'rundownNextStep', 'rundownOut',
  'rundownClearLayer', 'rundownClearAll', 'itemCue', 'takeidCue', 'takeidTake',
  'takeidOut', 'takeidNextStep', 'itemAction', 'takeidAction', 'rundownUndo', 'rundownRedo',
]);

/** Deny by default: new action routes cannot acquire an automatic replay by accident. */
const IDEMPOTENT_HELD_ROUTES: ReadonlySet<CallableRouteKey> = new Set(['itemPatchData']);
function canRetryHeld(key: CallableRouteKey): boolean {
  return routeTemplate(key).method === 'GET' || IDEMPOTENT_HELD_ROUTES.has(key);
}

/** Capture the operation's channel before selection or item targets can change. */
function heldChannel(key: CallableRouteKey, opts: CallOptions): string | null {
  if (key === 'rundownClearAll' || key === 'rundownUndo' || key === 'rundownRedo' || key === 'rundownEdit') return null;
  const body = opts.body as (SelectorBody & { channel?: string }) | undefined;
  const selector = body?.selector;
  if (selector && (selector.by === 'channel' || selector.by === 'layer')) return selector.channel;
  if (body?.channel) return body.channel;
  const itemId = opts.params?.itemId ?? (selector?.by === 'item' ? selector.itemId : undefined);
  const takeId = opts.params?.n ?? (selector?.by === 'takeId' ? selector.takeId : undefined);
  const item = store.document?.items.find(i => itemId !== undefined ? i.id === itemId :
    takeId !== undefined ? i.takeId === takeId : i.id === store.playout?.selected);
  return item?.target.channelId ?? null;
}

/** `PlayoutError.kind` plus what the client sees without a problem body. */
export type ProblemKind =
  | ErrorKind
  | 'unavailable'
  | 'starting'
  | 'unreachable'
  | 'stopped'
  | 'tooLarge'
  | 'preconditionRequired'
  | 'stale'
  | 'superseded'
  | 'tokenRequired'
  | 'http';

export class ApiError extends Error {
  readonly route: string;
  /** 0 when no answer arrived. */
  readonly status: number;
  /** Shown verbatim (UI.md words from the engine). */
  readonly title: string;
  readonly kind: ProblemKind;
  readonly detail: string | null;
  readonly errors: FieldError[];
  /** The whole problem body (route extras such as `options`, `holderItemId`, `step`, `degraded`). */
  readonly problem: Record<string, unknown>;
  /** Seconds, from `Retry-After`; `null` when absent. */
  readonly retryAfter: number | null;

  constructor(init: {
    route: string;
    status: number;
    title: string;
    kind: ProblemKind;
    detail?: string | null;
    errors?: FieldError[];
    problem?: Record<string, unknown>;
    retryAfter?: number | null;
  }) {
    super(init.title);
    this.name = 'ApiError';
    this.route = init.route;
    this.status = init.status;
    this.title = init.title;
    this.kind = init.kind;
    this.detail = init.detail ?? null;
    this.errors = init.errors ?? [];
    this.problem = init.problem ?? {};
    this.retryAfter = init.retryAfter ?? null;
  }

  /** The field error for a JSON pointer (`/channels/1/name`), for inline display. */
  fieldError(path: string): string | null {
    return this.errors.find((e) => e.path === path)?.message ?? null;
  }
}

export interface ApiConfig {
  /** `http://127.0.0.1:<port>`; `null` while the engine is not running. */
  origin: () => string | null;
  /** The launch token (`x-noplayout-token`); `null` in attached mode without the token file. */
  token: () => string | null;
  /** The access token (`Authorization: Bearer`), when the engine has one and no launch token. */
  accessToken: () => string | null;
  /** `busy` (409 ANSWER_RESTORE_FIRST): open the restore prompt (U1 renders it). */
  onBusy: (e: ApiError) => void;
  /** 401: the session displays the access-key state, not an error toast per request. */
  onTokenRequired: () => void;
  /** A current HTTP request failed to reach the engine. */
  onUnreachable: () => void;
  /** Session/process generation; late responses and held retries cannot cross it. */
  generation: () => number;
  fetch: typeof fetch;
  sleep: (ms: number) => Promise<void>;
}

const defaults = (): ApiConfig => ({
  origin: () => null,
  token: () => null,
  accessToken: () => null,
  generation: () => 0,
  onBusy: () => {},
  onTokenRequired: () => {},
  onUnreachable: () => {},
  fetch: (...args) => globalThis.fetch(...args),
  sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
});

let config: ApiConfig = defaults();

export function configureApi(partial: Partial<ApiConfig>): void {
  config = { ...config, ...partial };
}

/** Tests: back to the defaults. */
export function resetApi(): void {
  config = defaults();
  pendingDataPatches.clear();
}

export interface CallOptions {
  params?: PathParams;
  query?: Query;
  /** JSON unless a `FormData` (the library import). */
  body?: unknown;
  /** Settings: `If-Match: "<rev>"`. */
  ifMatch?: number | string;
  signal?: AbortSignal;
  /** Transport ordering: called immediately after fetch has been invoked, not answered. */
  onDispatched?: () => void;
  /** Safe reads / explicitly idempotent edits only: one held retry (default on). */
  retryHeld?: boolean;
  /** Preserve the original stream for a bounded canonical editor decoder.
   * Existing dispatch/status/generation policy still applies; errors parse a clone. */
  rawResponse?: boolean;
}

export interface ApiResponse<T> {
  status: number;
  body: T;
  /** 202: the op is accepted while a renderer restarts (ADR 0125 §1). */
  accepted: boolean;
  etag: string | null;
}

/** `x-noplayout-token` from the launch token, else `Authorization: Bearer` from the access token. */
export function authHeaders(): Record<string, string> {
  const token = config.token();
  if (token) return { 'x-noplayout-token': token };
  const access = config.accessToken();
  if (access) return { authorization: `Bearer ${access}` };
  return {};
}

/** The one status → kind table for answers without `kind` (settings problems, bare statuses). */
export function kindForStatus(status: number, title?: string): ProblemKind {
  switch (status) {
    case 401:
      return 'tokenRequired';
    case 404:
      return 'notFound';
    case 409:
      return 'conflict';
    case 413:
      return 'tooLarge';
    case 422:
      return 'invalid';
    case 428:
      return 'preconditionRequired';
    case 503:
      return title === W.ENGINE_STARTING ? 'starting' : 'unavailable';
    default:
      return status >= 500 ? 'failed' : 'http';
  }
}

const KINDS: ReadonlySet<string> = new Set<ErrorKind>([
  'notFound',
  'conflict',
  'invalid',
  'notOnAir',
  'held',
  'busy',
  'failed',
]);

/** Pure: an error answer (status, headers, parsed body or `null`) → `ApiError`. */
export function problemFromResponse(
  route: string,
  status: number,
  headers: { get(name: string): string | null },
  body: unknown,
): ApiError {
  const retryHeader = headers.get('retry-after');
  const retryAfter = retryHeader !== null && /^\d+$/.test(retryHeader) ? Number(retryHeader) : null;
  const problem = body && typeof body === 'object' ? (body as Record<string, unknown>) : null;
  if (!problem || typeof problem.title !== 'string') {
    const title = status === 413 ? W.REQUEST_TOO_LARGE : W.ANSWER_NOT_UNDERSTOOD;
    return new ApiError({ route, status, title, kind: kindForStatus(status), retryAfter });
  }
  const title = problem.title;
  const kind =
    status === 401 ? 'tokenRequired' :
    typeof problem.kind === 'string' && KINDS.has(problem.kind)
      ? (problem.kind as ErrorKind)
      : kindForStatus(status, title);
  const errors = Array.isArray(problem.errors)
    ? (problem.errors as FieldError[]).filter((e) => e && typeof e.path === 'string')
    : [];
  return new ApiError({
    route,
    status,
    title,
    kind,
    detail: typeof problem.detail === 'string' ? problem.detail : null,
    errors,
    problem,
    retryAfter,
  });
}

/** What a screen does with a problem (ADR-C's `kind` table). */
export type Behaviour =
  | 'retry' // held: the client already retried once; a second refusal shows the title
  | 'restorePrompt' // busy: the restore prompt is open (the hook ran)
  | 'takeIdUnknown' // notFound on a Take ID route: the Take ID zone turns red
  | 'fields' // invalid with `errors[]`: inline by JSON pointer
  | 'engine' // not running / not answering / starting: the top bar carries it
  | 'inline'; // anything else: an inline error line or toast with the title

export function behaviourFor(e: ApiError): Behaviour {
  switch (e.kind) {
    case 'held':
      return 'retry';
    case 'busy':
      return 'restorePrompt';
    case 'notFound':
      return e.route.startsWith('takeid') ? 'takeIdUnknown' : 'inline';
    case 'invalid':
      return e.errors.length > 0 ? 'fields' : 'inline';
    case 'tokenRequired':
    case 'unreachable':
    case 'stopped':
    case 'starting':
      return 'engine';
    default:
      return 'inline';
  }
}

function isFormData(body: unknown): body is FormData {
  return typeof FormData !== 'undefined' && body instanceof FormData;
}

async function parseBody(res: Response): Promise<unknown> {
  const type = res.headers.get('content-type') ?? '';
  if (res.status === 204) return null;
  if (/json/i.test(type)) {
    try {
      return await res.json();
    } catch {
      return null;
    }
  }
  const text = await res.text();
  return text.length ? text : null;
}

/** Raw editor consumers bound their own stream. Bound the status-hook clone too,
 * so inspecting an error cannot bypass the canonical decoder's 4 MiB ceiling. */
async function rawProblem(res:Response,signal?:AbortSignal):Promise<unknown>{
  const reader=res.body?.getReader();if(!reader)return null;
  const cancel=()=>{void reader.cancel().catch(()=>{});};signal?.addEventListener('abort',cancel,{once:true});
  const decoder=new TextDecoder('utf-8',{fatal:true});let bytes=0,text='';
  try{
    for(;;){signal?.throwIfAborted();const chunk=await reader.read();signal?.throwIfAborted();if(chunk.done)break;bytes+=chunk.value.byteLength;if(bytes>4_194_304)return null;text+=decoder.decode(chunk.value,{stream:true});}
    return JSON.parse(text+decoder.decode());
  }catch{return null;}
  finally{signal?.removeEventListener('abort',cancel);cancel();reader.releaseLock();}
}

// Markers live only while a patch is pending. A newer completed patch removes its marker,
// which still makes an older held patch stale (its marker no longer matches).
const pendingDataPatches = new Map<string, symbol>();

/** One request on a `routes.ts` key. Throws `ApiError`; never a bare `TypeError`. */
export async function call<T = unknown>(key: CallableRouteKey, opts: CallOptions = {}): Promise<ApiResponse<T>> {
  const fields = key === 'itemPatchData' && opts.body && typeof opts.body === 'object' && !isFormData(opts.body)
    ? Object.keys(opts.body).map(field => JSON.stringify([opts.params?.itemId, field])) : [];
  const marker = Symbol();
  for (const field of fields) pendingDataPatches.set(field, marker);
  try {
    return await request<T>(key, opts, () => fields.every(field => pendingDataPatches.get(field) === marker));
  } finally {
    for (const field of fields) if (pendingDataPatches.get(field) === marker) pendingDataPatches.delete(field);
  }
}

async function request<T>(key: CallableRouteKey, opts: CallOptions, patchCurrent: () => boolean): Promise<ApiResponse<T>> {
  const generation = config.generation();
  const channel = TRANSPORT_ROUTES.has(key) ? heldChannel(key, opts) : null;
  // Chained requests clear at the operator's press, not their delayed dispatch: a
  // held answer arriving after that press must survive a previously queued OUT.
  if (TRANSPORT_ROUTES.has(key) && !opts.onDispatched) clearHeldStatus();
  const ensureCurrent = () => {
    if (generation !== config.generation())
      throw new ApiError({ route: key, status: 0, title: W.ENGINE_STARTING, kind: 'stale' });
  };
  const origin = config.origin();
  if (!origin) {
    throw new ApiError({ route: key, status: 0, title: W.ENGINE_STOPPED, kind: 'stopped' });
  }
  const { method } = routeTemplate(key);
  const url = routeUrl(origin, key, opts.params, opts.query);
  const headers: Record<string, string> = { accept: 'application/json', ...authHeaders() };
  const credentialCurrent = () => headers['x-noplayout-token'] === authHeaders()['x-noplayout-token'] &&
    headers.authorization === authHeaders().authorization;
  const credentialSent = !!(headers['x-noplayout-token'] || headers.authorization);
  let body: BodyInit | undefined;
  if (opts.body !== undefined) {
    if (isFormData(opts.body)) {
      body = opts.body;
    } else {
      headers['content-type'] = 'application/json';
      body = JSON.stringify(opts.body);
    }
  }
  if (opts.ifMatch !== undefined) {
    headers['if-match'] = `"${opts.ifMatch}"`;
  }
  let res: Response;
  try {
    const pending = config.fetch(url, { method, headers, body, signal: opts.signal });
    opts.onDispatched?.();
    res = await pending;
  } catch (e) {
    if (opts.signal?.aborted) throw e;
    ensureCurrent();
    if (credentialCurrent()) config.onUnreachable();
    throw new ApiError({ route: key, status: 0, title: W.ENGINE_NOT_ANSWERING, kind: 'unreachable' });
  }
  // Editor binary contracts only; existing JSON/error/retry handling stays shared.
  const binary = key === 'editor:artifactDownload' || key === 'editor:captureDownload' || key === 'editor:referenceDownload';
  const parsed = opts.rawResponse ? res.ok ? res : await rawProblem(res.clone(),opts.signal) : binary && res.ok ? await res.blob() : await parseBody(res);
  ensureCurrent();
  if (res.ok) {
    const timed = parsed as { serverNow?: import('./types.ts').Ts } | null;
    if (timed?.serverNow) variables.sample(timed.serverNow);
    return {
      status: res.status,
      body: (opts.rawResponse ? res : parsed) as T,
      accepted: res.status === 202,
      etag: res.headers.get('etag'),
    };
  }
  const problem = problemFromResponse(key, res.status, res.headers, parsed);
  if (problem.kind === 'tokenRequired' && credentialSent && credentialCurrent()) config.onTokenRequired();
  // D4: never replay an on-air transport/cue after the operator's press.
  if (problem.kind === 'held' && TRANSPORT_ROUTES.has(key)) {
    // m4-wording §5.2: the line is composed here (channel name, W1), never the engine title.
    showHeldStatus(channel ? W.TRANSPORT_HELD(channelName(channel)) : W.TRANSPORT_HELD_ANY, generation, channel);
  } else if (problem.kind === 'held' && canRetryHeld(key) && opts.retryHeld !== false) {
    await config.sleep((problem.retryAfter ?? 1) * 1000);
    ensureCurrent();
    if (!patchCurrent()) throw new ApiError({ route: key, status: 0, title: '', kind: 'superseded' });
    return call<T>(key, { ...opts, retryHeld: false });
  }
  if (problem.kind === 'busy') {
    config.onBusy(problem);
  }
  if (opts.rawResponse) return {status:res.status,body:res as T,accepted:false,etag:res.headers.get('etag')};
  throw problem;
}

/** The `ETag: "<rev>"` of a settings answer as a number. */
export function revFromEtag(etag: string | null): number | null {
  const m = etag?.match(/^"?(\d+)"?$/);
  return m ? Number(m[1]) : null;
}
