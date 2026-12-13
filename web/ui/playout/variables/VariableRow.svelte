<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { toastVariableError } from '../../lib/variable-errors.ts';
  import * as api from '../../lib/api.ts';
  import { FIELD_CANCEL, FIELD_COMMIT } from '../../lib/field-keys.ts';
  import { holdModal, toast } from '../../lib/ui.svelte.ts';
  import { variables } from '../../lib/variables.svelte.ts';
  import { resetLabel } from '../../lib/variable-labels.ts';
  import type { VariableView } from '../../lib/types.ts';
  import { variablesW as W } from '../../wording/variables.ts';
  import { popup } from '../data/link/popup.ts';
  import ClockPill from './ClockPill.svelte';
  let { variable: v, full = false }: { variable: VariableView; full?: boolean } = $props();
  let editing = $state(false), setting = $state(false), followerMenu = $state(false);
  let raw = $state(''), error = $state('');
  let input = $state<HTMLInputElement | undefined>();
  const leader = $derived(v.type === 'clock' && v.follows ? variables.byId.get(v.follows) : null);
  $effect(() => { if (setting || followerMenu) return untrack(() => holdModal(() => { setting = false; followerMenu = false; })); });
  function fieldKeys(node: HTMLInputElement) {
    const commit = () => void save(); const cancel = () => { editing = false; error = ''; };
    node.addEventListener(FIELD_COMMIT, commit); node.addEventListener(FIELD_CANCEL, cancel);
    return { destroy() { node.removeEventListener(FIELD_COMMIT, commit); node.removeEventListener(FIELD_CANCEL, cancel); } };
  }
  async function edit(set = false) {
    raw = v.display; error = ''; editing = !set; setting = set;
    await tick(); input?.focus(); input?.select();
  }
  async function run(work: () => Promise<unknown>) {
    try { await work(); } catch (e) { if (toastVariableError(e, v.name)) return; if (e instanceof api.ApiError && e.kind !== 'busy' && e.kind !== 'stale') toast(e.title, { tone: 'error' }); }
  }
  function setYesNo(e: Event) {
    if (v.type !== 'yesNo') return;
    const target = e.currentTarget as HTMLInputElement, next = target.checked;
    target.checked = v.value;
    void run(() => api.setVariable(v.remoteName, next));
  }
  async function save() {
    if (!editing && !setting) return;
    let value: number | string = raw;
    if (v.type === 'number') {
      if (!/^[+-]?\d+$/.test(raw.trim())) { error = W.WHOLE; return; }
      value = Number(raw);
      if (v.max !== null && value > v.max) { error = W.HIGH_ERROR(v.max); return; }
      if (v.min !== null && value < v.min) { error = W.LOW_ERROR(v.min); return; }
    }
    try { await api.setVariable(v.remoteName, value); editing = false; setting = false; error = ''; }
    catch (e) {
      if (toastVariableError(e, v.name)) { editing = false; setting = false; error = ''; return; }
      if (e instanceof api.ApiError) error = e.errors[0]?.message ?? e.title;
    }
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); editing = false; setting = false; error = ''; }
    if (e.key === 'Enter' && !e.ctrlKey && !e.metaKey && !e.shiftKey) { e.preventDefault(); void save(); }
  }
  function limit(step: number): string | undefined {
    if (v.type !== 'number') return;
    if (v.min !== null && v.value + step < v.min) return W.LOWEST(v.name, v.min);
    if (v.max !== null && v.value + step > v.max) return W.HIGHEST(v.name, v.max);
  }
</script>
<div class="row" class:two-line={!!v.subLabel || !!leader} data-variable-editor data-variable={v.remoteName} oncontextmenu={(e) => { if (leader) { e.preventDefault(); followerMenu = true; } }} role="group" aria-label={v.name}>
  <div class="name"><b>{v.name}</b>{#if v.subLabel}<small>{v.subLabel}</small>{/if}{#if leader}<small>{W.FOLLOWS(leader.name)}</small>{/if}</div>
  <div class="value">
    {#if v.type === 'yesNo'}
      <label>{v.value ? W.YES : W.NO} <input type="checkbox" role="switch" checked={v.value} aria-label={v.name} onchange={setYesNo} /></label>
    {:else if editing}
      <input aria-label={v.name} bind:this={input} bind:value={raw} use:fieldKeys onkeydown={key} class:invalid={!!error} />
    {:else}
      <button class="value-button" onclick={() => edit()}>{#if v.type === 'clock'}<ClockPill variable={v} />{:else}{v.display}{/if}</button>
    {/if}
    {#if error}<div class="error">● {error}</div>{/if}
  </div>
  <div class="controls">
    {#if v.type === 'number'}
      {#each v.steps as step, i (i)}<span class="step" title={limit(step)}><button disabled={!!limit(step)} onclick={() => run(() => api.addVariable(v.remoteName, step))}>{step < 0 ? `−${Math.abs(step)}` : `+${step}`}</button>{#if limit(step)}<span class="limit-tooltip" role="tooltip">{limit(step)}</span>{/if}</span>{/each}
    {:else if v.type === 'text'}
      {#each v.quickValues as value, i (i)}<button class:current={v.value === value} onclick={() => run(() => api.setVariable(v.remoteName, value))}>{value}</button>{/each}
    {:else if v.type === 'clock'}
      {#if !leader || full}<button onclick={() => run(() => api.startVariable(v.remoteName))}>{W.START}</button><button onclick={() => run(() => api.stopVariable(v.remoteName))}>{W.STOP}</button>{/if}
      <button onclick={() => edit(true)}>{W.SET}</button>
      {#each v.resetValuesMs as ms, i (i)}<button onclick={() => run(() => api.resetVariable(v.remoteName, i))}>↺ {resetLabel(ms)}</button>{/each}
    {/if}
  </div>
  {#if setting}
    <div class="popover" data-popup-above use:popup={() => setting = false} role="dialog" aria-label={W.SET_TITLE(v.name)}>
      <h3>{W.SET_TITLE(v.name)}</h3><label>{W.TIME}<input bind:this={input} bind:value={raw} onkeydown={key} /></label>
      <p>{W.SET_HELP}</p>{#if error}<p class="error">● {error}</p>{/if}
      <button onclick={() => setting = false}>{W.CANCEL} Esc</button><button class="primary" onclick={save}>{W.SET_BUTTON} Enter</button>
    </div>
  {/if}
  {#if followerMenu}<div class="popover" data-popup-above use:popup={() => followerMenu = false} role="menu"><button onclick={() => { followerMenu = false; void run(() => api.startVariable(v.remoteName)); }}>{W.START}</button><button onclick={() => { followerMenu = false; void run(() => api.stopVariable(v.remoteName)); }}>{W.STOP}</button></div>{/if}
</div>
<style>
  .row { display:flex; gap:12px; align-items:center; height:52px; min-height:52px; padding:9px 0 10px; border-bottom:1px solid var(--border); position:relative; }
  .row.two-line { height:60px; min-height:60px; }
  .name { width:115px; flex-shrink:0; font-size:14px; } small { display:block; white-space:nowrap; font-size:12px; color:var(--text-3); margin-top:4px; }
  .value { min-width:65px; } .value input { width:90px; } .value-button { border:0; padding:0; background:none; font-size:20px; font-weight:700; font-variant-numeric:tabular-nums; }
  .controls { display:flex; gap:5px; flex-wrap:wrap; margin-left:auto; } .controls button { padding:0 8px; font-size:13px; }
  .current { border-color:var(--text-2); background:var(--surface-3); }
  .step { position:relative; } .limit-tooltip { display:none; position:absolute; right:0; bottom:100%; width:max-content; padding:6px 8px; border:1px solid var(--border-strong); background:var(--surface-2); color:var(--text-2); font-size:13px; z-index:21; } .step:hover .limit-tooltip { display:block; }
  .popover { position:absolute; bottom:100%; right:0; width:370px; overflow:auto; background:var(--surface-2); border:1px solid var(--border-strong); padding:16px; border-radius:8px; z-index:20; }
  .popover p { font-size:13px; color:var(--text-2); } .error { color:var(--error)!important; font-size:13px; margin-top:4px; } .invalid { border-color:var(--error); }
  input[type=checkbox] { appearance:none; position:relative; width:38px; height:22px; padding:0; border:0; border-radius:11px; background:var(--border-strong); vertical-align:middle; }
  input[type=checkbox]::after { content:''; position:absolute; top:3px; left:3px; width:16px; height:16px; background:#fff; border-radius:50%; }
  input[type=checkbox]:checked { background:var(--focus); } input[type=checkbox]:checked::after { left:19px; }
</style>
