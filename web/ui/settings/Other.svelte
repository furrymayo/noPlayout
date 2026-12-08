<script lang="ts">
  import { call } from '../lib/api.ts';
  import { copyText, revealPath } from '../lib/app.ts';
  import { store } from '../lib/store.svelte.ts';
  import type { Settings } from '../lib/types.ts';
  import { toast } from '../lib/ui.svelte.ts';
  import { NDI_SITE } from '../health.ts';
  import { openExternal } from '../links.ts';
  import { setup as WSetup } from '../wording/setup.ts';
  import { settings as W } from '../wording/settings.ts';
  import NOTICE from '../../../NOTICE?raw';
  import Disclosure from './Disclosure.svelte';
  import { logLevel, logOption, type LogOption } from './hotkeys-edit.ts';
  let { section, doc, onedit }: { section: 'storage' | 'diagnostics' | 'about'; doc: Settings; onedit: (doc: Settings) => void } = $props();
  let licences = $state(false);
  async function diagnostics() {
    try { const r = await call('diagnostics'); if (await copyText(JSON.stringify(r.body, null, 2))) toast(W.DIAGNOSTICS_COPIED); else toast(W.DIAGNOSTICS_COPY_FAILED, { tone: 'error' }); }
    catch { toast(W.DIAGNOSTICS_COPY_FAILED, { tone: 'error' }); }
  }
</script>
<div class="fields">
  {#if section === 'storage'}
    {#if store.settings.status?.paths}
      <p>{W.STORAGE_FOLDER}</p><p class="mono">{store.settings.status.paths.data}</p>
      <button type="button" onclick={() => revealPath(store.settings.status!.paths!.data)}>{W.STORAGE_OPEN}</button>
    {/if}
    <Disclosure label={W.ADVANCED}>
      {#if store.settings.status?.lastGoodAt}<p>{W.LAST_GOOD(new Date(store.settings.status.lastGoodAt).toLocaleString())}</p>{/if}
      {#if store.playout?.autosave}{@const a = store.playout.autosave}<p>{a.state === 'saved' ? W.AUTOSAVE_SAVED : a.state === 'saving' ? W.AUTOSAVE_SAVING : W.AUTOSAVE_FAILING(a.reason ?? '')}</p>{/if}
    </Disclosure>
  {:else if section === 'diagnostics'}
    <div class="actions"><button type="button" onclick={diagnostics}>{W.COPY_DIAGNOSTICS}</button>{#if store.settings.status?.paths?.logs}<button type="button" onclick={() => revealPath(store.settings.status!.paths!.logs)}>{W.OPEN_LOGS}</button>{/if}</div>
    <p class="hint">{W.DIAGNOSTICS_HELP}</p>
    <Disclosure label={W.ADVANCED}>
      <label>{W.LOG_LEVEL}<select value={logOption(doc.diagnostics.logLevel)} onchange={(e) => onedit({ ...doc, diagnostics: { ...doc.diagnostics, logLevel: logLevel(e.currentTarget.value as LogOption) } })}><option value="normal">{W.LOG_NORMAL}</option><option value="detailed">{W.LOG_DETAILED}</option><option value="everything">{W.LOG_EVERYTHING}</option></select></label><p class="hint">{W.LOG_LEVEL_NOTE}</p>
    </Disclosure>
  {:else}
    {#if store.health}<h3>{W.ABOUT_VERSION(store.health.engine.version)}</h3>{/if}
    <p>{W.ABOUT_OGRAF}</p><p>{W.ABOUT_CEF}</p>
    {#if store.health?.renderer.cef_version && store.health.renderer.chromium_version}<p>{W.ABOUT_CEF_VERSION(store.health.renderer.chromium_version, store.health.renderer.cef_version)}</p>{/if}
    <p>{W.ABOUT_NDI} <button type="button" class="link ndi-link" onclick={() => openExternal(NDI_SITE)}>{WSetup.NDI_LINK}</button></p>
    <button type="button" onclick={() => licences = !licences}>{licences ? W.ABOUT_LICENCES_HIDE : W.ABOUT_LICENCES}</button>
    {#if licences}<pre>{NOTICE}</pre>{/if}
  {/if}
</div>
