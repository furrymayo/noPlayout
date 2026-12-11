<script lang="ts">
  import { onMount } from 'svelte';
  import { ApiError, putItemLink } from '../../../lib/api.ts';
  import { applyChange } from '../../../lib/store.svelte.ts';
  import { variables, serverNowUs } from '../../../lib/variables.svelte.ts';
  import { formatValue, formatsFor, incompatibleReason, type FormatField } from '../../../lib/variable-format.ts';
  import type { LinkFormat, VariableView } from '../../../lib/types.ts';
  import { variablesW as W } from '../../../wording/variables.ts';
  import type { FieldModel } from '../schema-form/model.ts';
  import { popup } from './popup.ts';
  import { createFromField, kindForField, rankVariables, reportLinkError } from './model.ts';
  let { itemId, field, value, initial = null, onclose }: { itemId: string; field: FieldModel; value: unknown; initial?: VariableView | null; onclose: () => void } = $props();
  let search = $state(''), chosen = $state<VariableView | null>(null), format = $state<LinkFormat>('identity'), index = $state(0), error = $state('');
  let input = $state<HTMLInputElement | undefined>();
  const kind = $derived(kindForField(field)!);
  const target = $derived<FormatField>({ kind, min: field.min, max: field.max, choices: field.options?.map(o => ({ value: String(o.value), label: o.label })) });
  const ranked = $derived(rankVariables(variables.items, field.label, kind, search));
  const suggested = $derived(ranked.suggested);
  const others = $derived(ranked.others);
  const rows = $derived([...suggested, ...others].filter(v => formatsFor(v.type, kind).length));
  // LinkedField owns the popup's modal lease across picker/format/menu transitions.
  onMount(() => { input?.focus(); if (initial) { chosen = initial; format = formatsFor(initial.type, kind)[0]!; } });
  async function link(v: VariableView, f: LinkFormat) {
    try { const defaults = formatsFor(v.type, kind)[0]; applyChange((await putItemLink(itemId, field.key, { variableId: v.id, ...(f === defaults ? {} : { format: f }) })).body); onclose(); }
    catch (e) { reportLinkError(e); }
  }
  function pick(v: VariableView) {
    const formats = formatsFor(v.type, kind); if (!formats.length) return;
    if (formats.length === 1 || formats[0] === 'identity') void link(v, formats[0]!);
    else { chosen = v; format = formats[0]!; }
  }
  async function create() { try { await createFromField(itemId, field, value); onclose(); } catch (e) { if (e instanceof ApiError) error = e.errors[0]?.message ?? e.title; } }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') { e.preventDefault(); onclose(); }
    if (chosen) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); index = (index + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % Math.max(1, rows.length); }
    if (e.key === 'Enter' && !e.ctrlKey && !e.shiftKey && rows[index]) { e.preventDefault(); pick(rows[index]!); }
  }
</script>
<div class="picker" use:popup={onclose} role="dialog" aria-label={W.LINK_TITLE(field.label)} tabindex="-1" onkeydown={key}>
  {#if chosen}
    <h3>{chosen.name} → {field.label}</h3><p class="sub-line">{W.FORMAT_PAIR(W.TYPES[chosen.type], kind === 'boolean' ? W.TYPES.yesNo : kind)}</p>
    <div class="format-list">{#each formatsFor(chosen.type, kind) as f}<label class="format"><input type="radio" bind:group={format} value={f} />{W.FORMATS[f]}{#if f in W.FORMAT_EXAMPLES}<span class="example">{W.FORMAT_EXAMPLES[f as keyof typeof W.FORMAT_EXAMPLES]}</span>{/if}</label>{/each}</div>
    <p>{W.NOW(String(formatValue(chosen, format, serverNowUs(), target) ?? value ?? ''))}</p>
    {#if chosen.type === 'clock' && kind === 'text'}<p>{W.CLOCK_NOTE}</p>{/if}
    <footer><button onclick={() => chosen = null}>{W.BACK}</button><button class="primary" onclick={() => chosen && link(chosen, format)}>{W.LINK_BUTTON}</button></footer>
  {:else}
    <h3>{W.LINK_TITLE(field.label)}</h3><p>{W.LINK_HELP}</p><input aria-label={W.SEARCH} placeholder={W.SEARCH} bind:this={input} bind:value={search} oninput={() => index = 0} />
    <div class="list">{#each [{ name: W.SUGGESTED, items: suggested }, { name: `${W.SOURCE} · ${variables.items.length}`, items: others }] as group}<div class="label">{group.name}</div>{#each group.items as v (v.id)}<div class="picker-row"><button class:active={rows[index]?.id === v.id} disabled={!!incompatibleReason(v.type, kind)} title={incompatibleReason(v.type, kind) ?? undefined} onclick={() => pick(v)}><b>{v.name}</b><span>{W.TYPES[v.type]}</span><span>{v.display}</span></button>{#if incompatibleReason(v.type, kind)}<span class="reason" role="tooltip">{incompatibleReason(v.type, kind)}</span>{/if}</div>{/each}{/each}</div>
    {#if error}<p class="error">● {error}</p>{/if}<footer><div><button onclick={create}>{W.NEW_FROM(field.label)}</button><small>{kind === 'boolean' ? W.TYPES.yesNo : kind === 'integer' || kind === 'number' ? W.TYPES.number : W.TYPES.text} · {W.FIELD_RANGE(field.min, field.max)}{W.FROM_FIELD}</small></div><button onclick={onclose}>{W.CANCEL}</button></footer>
  {/if}
</div>
<style>
  .picker-row { position:relative; } .reason { display:none; position:absolute; right:8px; bottom:100%; padding:6px 8px; color:var(--text-2); background:var(--surface-2); border:1px solid var(--border-strong); font-size:12px; z-index:1; } .picker-row:hover .reason { display:block; }
  .picker { position:absolute; left:0; top:100%; width:540px; max-width:calc(100vw - 48px); display:flex; flex-direction:column; overflow:hidden; background:var(--surface-2); border:1px solid var(--border-strong); border-radius:8px; padding:16px; z-index:30; } h3 { margin:0 0 8px; font-size:18px; } p { font-size:13px; color:var(--text-2); } input:not([type=radio]) { width:100%; } .list { height:352px; flex:0 1 352px; min-height:0; overflow:auto; margin:12px 0; } .format-list { min-height:0; overflow:auto; } h3, footer, .picker > p, .picker > input { flex-shrink:0; } .example { margin-left:auto; color:var(--text-3); font-variant-numeric:tabular-nums; } .sub-line { color:var(--text-3); } .list button { display:flex; width:100%; gap:12px; text-align:left; border:0; } .list button b { flex:1; } .list button span { font-size:12px; color:var(--text-3); } .label { padding:10px 8px 4px; } .active { background:var(--surface-3); outline:1px solid var(--focus); outline-offset:-1px; } footer { display:flex; align-items:center; gap:12px; justify-content:space-between; border-top:1px solid var(--border); padding-top:12px; } small { display:block; font-size:12px; color:var(--text-3); } .format { display:flex; gap:8px; align-items:center; padding:8px; } input[type=radio] { accent-color:var(--focus); } .error { color:var(--error); }
</style>
