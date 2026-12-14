<script lang="ts">
  import { untrack } from 'svelte';
  import { isFieldElement } from '../../../lib/hotkeys.ts';
  import { toastVariableError } from '../../../lib/variable-errors.ts';
  import { ApiError } from '../../../lib/api.ts';
  import { FIELD_CANCEL, FIELD_COMMIT } from '../../../lib/field-keys.ts';
  import { clockTicker } from '../../../lib/clock-ticker.ts';
  import { store } from '../../../lib/store.svelte.ts';
  import { holdModal } from '../../../lib/ui.svelte.ts';
  import { variables, serverNowUs } from '../../../lib/variables.svelte.ts';
  import { formatsFor, formatValue, type FormatField } from '../../../lib/variable-format.ts';
  import { navigate } from '../../../shell/router.ts';
  import type { RundownItem, VariableView } from '../../../lib/types.ts';
  import { variablesW as W } from '../../../wording/variables.ts';
  import Field from '../schema-form/Field.svelte';
  import type { FieldModel } from '../schema-form/model.ts';
  import { popup } from './popup.ts';
  import LinkPicker from './LinkPicker.svelte';
  import { kindForField, reportLinkError, setLinked, unlink } from './model.ts';
  import { deletedNotices } from './notices.svelte.ts';
  let { field, item, value, error: typedError, onInput, onFocus, onBlur }: { field: FieldModel; item: RundownItem; value: unknown; error?: string; onInput: (v: unknown) => void; onFocus?: () => void; onBlur?: () => void } = $props();
  const link = $derived(item.links[field.key]);
  const variable = $derived(link ? variables.byId.get(link.variableId) : undefined);
  const kind = $derived(kindForField(field));
  const target = $derived<FormatField>({ kind: kind!, min: field.min, max: field.max, choices: field.options?.map(o => ({ value: String(o.value), label: o.label })) });
  let focused = $state(false), dirty = false, draft = $state<unknown>(''), error = $state('');
  let picker = $state(false), menu = $state(false), formatInitial = $state<VariableView | null>(null);
  let clockText = $state<unknown>(undefined);
  const formatted = $derived(variable && link ? formatValue(variable, link.format, serverNowUs(), target) : undefined);
  const current = $derived(variable?.type === 'clock' && variable.running ? clockText ?? formatted : formatted);
  const shortFormat = $derived(link && (link.format === 'mss' || link.format === 'seconds') ? W.SHORT_FORMATS[link.format] : link ? W.FORMATS[link.format] : '');
  const clockDriver = $derived(field.kind === 'boolean' && field.label.toLowerCase() === 'clock running'
    ? Object.values(item.links).map(l => variables.byId.get(l.variableId)).find(v => v?.type === 'clock' && !v.follows)
    : undefined);
  const uses = $derived(store.document?.items.reduce((n,i) => n + Object.values(i.links).filter(l => l.variableId === variable?.id).length, 0) ?? 0);
  $effect(() => {
    const v = variable, l = link, t = target;
    if (v?.type === 'clock' && v.running && l) return clockTicker.mount(now => String(formatValue(v, l.format, now, t) ?? ''), value => { clockText = t.kind === 'number' || t.kind === 'integer' ? Number(value) : value; });
  });
  $effect(() => { if (menu || picker) return untrack(() => holdModal(() => { menu = false; picker = false; })); });
  function focus() { focused = true; draft = current ?? value; dirty = false; onFocus?.(); }
  async function commit() {
    if (!dirty || !variable || !link) return;
    dirty = false;
    const name = variable.name;
    try { await setLinked(variable, link, draft); error = ''; }
    catch (e) { if (toastVariableError(e, name)) return; error = e instanceof ApiError ? e.errors[0]?.message ?? e.title : e instanceof Error ? e.message : ''; }
  }
  function blur() { if (variable) void commit(); focused = false; onBlur?.(); }
  function change(value: unknown) {
    if (!variable) { onInput(value); return; }
    draft = value; dirty = true; error = '';
    if (field.kind === 'boolean' || field.kind === 'select') void commit();
  }
  function keys(node: HTMLElement) {
    const save = () => { if (variable) void commit(); };
    const cancel = () => { dirty = false; focused = false; error = ''; };
    node.addEventListener('keydown', localKey);
    node.addEventListener(FIELD_COMMIT, save, true); node.addEventListener(FIELD_CANCEL, cancel, true);
    return { destroy() { node.removeEventListener('keydown', localKey); node.removeEventListener(FIELD_COMMIT, save, true); node.removeEventListener(FIELD_CANCEL, cancel, true); } };
  }
  function localKey(e: KeyboardEvent) {
    if (!variable || !isFieldElement(e.target as Element)) return;
    if (e.key === 'Enter' && !e.ctrlKey && !e.shiftKey && !e.metaKey) { e.preventDefault(); void commit(); (e.target as HTMLElement).blur(); }
    if (e.key === 'Escape') { dirty = false; error = ''; (e.target as HTMLElement).blur(); }
  }
</script>
<div class="linked-field" data-variable-editor class:linked={!!variable} use:keys role="group" aria-label={field.label}>
  {#if kind}
    {#if variable && link}<button class="tag" onclick={() => menu = !menu}>⇄ {variable.name}{link.format !== formatsFor(variable.type, kind)[0] ? ` · ${shortFormat}` : ''} ▾</button>
    {:else}<button class="link" aria-label={`${field.label} · ${W.LINK}`} onclick={() => { picker = true; formatInitial = null; }}><span class="link-symbol">⇄</span><span class="link-label">{W.LINK}</span></button>{/if}
  {/if}
  <Field {field} itemId={item.id} value={variable ? focused ? draft : current ?? value : value} error={error || typedError || null} onInput={change} onFocus={focus} onBlur={blur} />
  {#if clockDriver}<small class="clock-warning" class:warn={value === true}>{W.CLOCK_WARNING(clockDriver.name)}</small>{/if}
  {#if focused && variable}<small>{W.CHANGES(variable.name, uses)}</small>{/if}
  {#if deletedNotices[item.id]?.[field.key]}<small>{deletedNotices[item.id]?.[field.key]}</small>{/if}
  {#if menu && variable && link}<div class="tag-menu" use:popup={() => menu = false} role="menu"><b>{variable.name} · {W.SOURCE} · {variable.display}</b><button onclick={() => { menu = false; picker = true; formatInitial = null; }}>{W.CHANGE}</button><button onclick={() => { menu = false; picker = true; formatInitial = variable ?? null; }}>{W.FORMAT_MENU}</button><button onclick={() => navigate({ screen: 'datasources' })}>{W.OPEN}</button><button onclick={() => { const l = untrack(() => link); menu = false; if (l) void unlink(item.id, field.key, l).catch(reportLinkError); }}>{W.UNLINK(String(current ?? value ?? ''))}</button></div>{/if}
  {#if picker}<LinkPicker itemId={item.id} {field} value={current ?? value} initial={formatInitial} onclose={() => picker = false} />{/if}
</div>
<style>
  .clock-warning { color:var(--text-3); } .clock-warning.warn { color:var(--warn); }
  .link-label { display:none; } .link:hover .link-label, .link:focus .link-label { display:inline; } .link:hover .link-symbol, .link:focus .link-symbol { display:none; }
  .linked-field { position:relative; min-width:0; } .link,.tag { position:absolute; right:0; top:-5px; height:24px; padding:0 5px; font-size:12px; background:var(--surface-1); color:var(--ok); border:0; z-index:1; } .link { color:var(--text-3); } .link:hover,.link:focus { border:1px solid var(--border-strong); } .linked :global(input:not([type=checkbox])),.linked :global(select),.linked :global(textarea) { border-left:3px solid var(--ok); } small { display:block; margin-top:6px; font-size:12px; color:var(--text-2); } .tag-menu { position:absolute; right:0; top:26px; background:var(--surface-2); padding:12px; border:1px solid var(--border-strong); z-index:25; width:300px; overflow:auto; display:grid; } .tag-menu b { font-size:12px; margin-bottom:6px; } .tag-menu button { text-align:left; border:0; }
</style>
