<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiError, call } from '../lib/api.ts';
  import { adoptRotatedToken, copyText, lanAddresses } from '../lib/app.ts';
  import { OTHER_PATHS } from '../lib/routes.ts';
  import { channelName, store } from '../lib/store.svelte.ts';
  import type { FieldError, RundownItem, Settings, TokenRotateResponse } from '../lib/types.ts';
  import { openDialog, toast } from '../lib/ui.svelte.ts';
  import { openExternal } from '../links.ts';
  import { settings as W } from '../wording/settings.ts';
  import { errors as WE } from '../wording/errors.ts';
  import Disclosure from './Disclosure.svelte';
  import { variables } from '../lib/variables.svelte.ts';
  import { variablesW as V } from '../wording/variables.ts';
  import { variableRequests } from './variable-requests.ts';
  const example = $derived(variables.items.find(v => v.type === 'number') ?? variables.items[0]);
  const exampleClock = $derived(variables.items.find(v => v.type === 'clock'));
  const examples = $derived([example, exampleClock].filter((v, i, a) => v && a.indexOf(v) === i));
  import { apiAddress, fireRows, parseTakeId, portInUse, SCOPES, scopeLabel, tokenStateLine, generateToken, rossTalkLine, tryResult } from './remote.ts';
  import { errorAt } from './validate.ts';
  let { doc, errors, onedit }: { doc: Settings; errors: FieldError[]; onedit: (doc: Settings) => void } = $props();
  let lan = $state<string[]>([]);
  let number = $state('12'); let result = $state<string | null>(null);
  let rotating = $state(false); let key = $state<string | null>(null); let rotateError = $state<string | null>(null);
  let advanced = $state(false);
  const failure = $derived(portInUse(store.health?.listener));
  const address = $derived(apiAddress(lan, store.settings.document?.server.port ?? doc.server.port));
  const ross = $derived(rossTalkLine(store.health?.rosstalk));
  $effect(() => { if (failure || ross?.tone === 'error') advanced = true; });
  onMount(() => { void lanAddresses().then((a) => lan = a); });
  function server(p: Partial<Settings['server']>) { onedit({ ...doc, server: { ...doc.server, ...p } }); }
  function rosstalk(p: Partial<Settings['rosstalk']>) { onedit({ ...doc, rosstalk: { ...doc.rosstalk, ...p } }); }
  async function lookup() {
    const n = parseTakeId(number); if (n === null) { result = W.TRY_INVALID; return; }
    try { const r = await call<RundownItem>('takeidGet', { params: { n } }); result = tryResult(r.body, channelName(r.body.target.channelId, store)); }
    catch (e) { result = e instanceof ApiError ? e.title : WE.ENGINE_NOT_ANSWERING; }
  }
  async function rotate() {
    if (rotating || key) return;
    rotating = true; rotateError = null;
    try {
      const r = await openDialog({ title: W.ROTATE_CONFIRM_TITLE, body: [W.ROTATE_CONFIRM_BODY], buttons: [{ id: 'cancel', label: W.ROTATE_CANCEL, isDefault: true }, { id: 'rotate', label: W.ROTATE_CONFIRM_BUTTON }], cancelId: 'cancel' });
      if (r.button !== 'rotate') return;
      const response = await call<TokenRotateResponse>('tokenRotate');
      // Only this component owns the one-time result. Never toast/log it or put it in settings.
      store.engine.token = response.body.token;
      adoptRotatedToken(response.body.token);
      key = response.body.token;
    } catch (e) { rotateError = e instanceof ApiError ? e.title : WE.ENGINE_NOT_ANSWERING; }
    finally { rotating = false; }
  }
  async function copy(text: string) { if (!(await copyText(text))) toast(W.COPY_FAILED, { tone: 'error' }); }
</script>
<div class="fields">
  <label>{W.API_ADDRESS}<code>{address}</code><button type="button" onclick={() => copy(address)}>{W.COPY}</button><button type="button" onclick={() => store.engine.origin && openExternal(`${store.engine.origin}${OTHER_PATHS.apiDocs}`)}>{W.OPEN_API_DOCS}</button></label>
  {#if store.health?.remote}<p>{W.CONTROLLERS(store.health.remote.eventClients)}{#if store.health.remote.lastCommand} · {W.LAST_COMMAND(new Date(store.health.remote.lastCommand.atUtcMs).toLocaleTimeString(), store.health.remote.lastCommand.text)}{/if}</p>{/if}
  {#if failure}<p class="error">● ! {failure.reason}</p>{/if}
  {#if ross?.tone === 'error'}<p class="error">● ! {ross.text}</p>{/if}
  <p class="hint">{W.COMPANION_HINT}</p>
  <div class="request-tables"><section>
  <h3>{W.FIRE_TITLE}</h3><p class="hint">{W.FIRE_HELP}</p>
  <table><thead><tr><th>{W.FIRE_BUTTON_DOES}</th><th>{W.FIRE_REQUEST(12)}</th><th></th></tr></thead><tbody>{#each fireRows(address) as row}<tr><td>{row.does}</td><td><code>{row.request}</code></td><td><button type="button" onclick={() => copy(row.copy)}>{W.COPY}</button></td></tr>{/each}</tbody></table>
  <label>{W.TRY_LABEL}<input value={number} inputmode="numeric" oninput={(e) => { number = e.currentTarget.value; result = null; }} /><button type="button" onclick={lookup}>{W.TRY_BUTTON}</button></label><p class="hint">{W.TRY_NOTE}</p>{#if result}<p role="status">{result}</p>{/if}
  </section>{#if example}<section><h3>{V.SOURCE}</h3><table data-testid="remote-variables"><thead><tr><th>{W.FIRE_BUTTON_DOES}</th><th>{`Request (example: ${examples.map(v => v!.name).join(', ')})`}</th><th></th></tr></thead><tbody>{#each examples.flatMap(v => variableRequests(address, v!)) as row}<tr><td>{row.does}</td><td><code>{row.request}</code></td><td><button type="button" onclick={() => copy(row.copy)}>{W.COPY}</button></td></tr>{/each}</tbody></table></section>{/if}</div>
  <Disclosure label={W.ADVANCED} bind:open={advanced}>
    <div class="fields">
      <label>{W.PORT}<input data-testid="api-port" type="number" min="1024" max="65535" value={doc.server.port} oninput={(e) => server({ port: Number(e.currentTarget.value) })} /></label>
      {#if errorAt(errors, '/server/port')}<p class="error">{errorAt(errors, '/server/port')}</p>{/if}
      {#if failure}<div class="actions"><p class="error">● ! {failure.reason}</p><button type="button" onclick={() => server({ port: failure.suggested })}>{W.PORT_IN_USE_USE(failure.suggested)}</button><button type="button" onclick={() => document.querySelector<HTMLInputElement>('[data-testid=api-port]')?.focus()}>{W.PORT_IN_USE_CHOOSE}</button><span class="hint">{W.PORT_CHOOSE_HINT}</span></div>{/if}
      <label>{W.WHO_CAN_CONNECT}<select value={doc.server.scope} onchange={(e) => server({ scope: e.currentTarget.value as Settings['server']['scope'] })}>{#each SCOPES as scope}<option value={scope}>{scopeLabel(scope)}</option>{/each}</select></label>
      <label>{W.ACCESS_TOKEN}<input type="password" autocomplete="off" value={typeof doc.server.accessToken === 'string' ? doc.server.accessToken : ''} oninput={(e) => server({ accessToken: e.currentTarget.value || null })} /><button type="button" onclick={() => server({ accessToken: generateToken() })}>{W.TOKEN_GENERATE}</button>{#if typeof doc.server.accessToken === 'string'}<button type="button" onclick={() => copy(doc.server.accessToken as string)}>{W.TOKEN_COPY}</button>{/if}</label>
      <p class="hint">{tokenStateLine(doc.server.accessToken)}</p>{#if errorAt(errors, '/server/accessToken')}<p class="error">{errorAt(errors, '/server/accessToken')}</p>{/if}
      <h3>{W.CONTROL_TITLE}</h3><label><input type="checkbox" checked={doc.rosstalk.enabled} onchange={(e) => rosstalk({ enabled: e.currentTarget.checked })} />{W.ROSSTALK_LABEL}<span class="hint">{W.ROSSTALK_SUB}</span></label>
      <label>{W.ROSSTALK_PORT}<input data-testid="rosstalk-port" type="number" min="1024" max="65535" value={doc.rosstalk.port} oninput={(e) => rosstalk({ port: Number(e.currentTarget.value) })} /></label>{#if errorAt(errors, '/rosstalk/port')}<p class="error">{errorAt(errors, '/rosstalk/port')}</p>{/if}
      {#if ross?.tone === 'error' && ross.suggested !== null}<div class="actions"><p class="error">● ! {ross.text}</p><button type="button" onclick={() => rosstalk({ port: ross!.suggested! })}>{W.PORT_IN_USE_USE(ross.suggested)}</button><button type="button" onclick={() => document.querySelector<HTMLInputElement>('[data-testid=rosstalk-port]')?.focus()}>{W.PORT_IN_USE_CHOOSE}</button><span class="hint">{W.PORT_CHOOSE_HINT}</span></div>{/if}
      <p class="hint">{W.ROSSTALK_HELP}</p><p class="hint">{W.ROSSTALK_SAME_SCOPE}</p>{#if ross && ross.tone !== 'error'}<p class={ross.tone}>{ross.text}</p>{/if}
    </div>
  </Disclosure>
  <div class="section-block fields">
    <h3>{W.ACCESS_KEY_TITLE}</h3><p class="hint">{W.ACCESS_KEY_HELP}</p>
    <button type="button" onclick={rotate} disabled={rotating || key !== null}>{W.ROTATE_BUTTON}</button>
    {#if rotateError}<p class="error" role="alert">{rotateError}</p>{/if}
    {#if key}<div role="status" class="fields"><p>{W.ROTATE_RESULT(key)}</p><div class="actions"><button type="button" onclick={() => key && copy(key)}>{W.ROTATE_COPY}</button><button type="button" onclick={() => key = null}>{W.ROTATE_DONE}</button></div></div>{/if}
  </div>
</div>
<style>
  .request-tables { display:flex; gap:24px; align-items:flex-start; flex-wrap:wrap; }
  .request-tables section { flex:1 1 440px; min-width:0; overflow:auto; }
</style>
