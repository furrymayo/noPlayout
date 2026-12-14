<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import type { CustomAction, DataValue, Document } from '../../../shared/designed';
  import type { GuardProps } from '../panels/interfaces';
  import { panels as W } from '../../wording/edit-panels';
  import { copyJson } from '../../lib/clone';
  import { freshId, setAction } from '../fields/model';
  import ValueEditor from '../fields/ValueEditor.svelte';
  let { document: design, onChange, registerSaveGuard, onPendingChange }: GuardProps & { document: Document; onChange(next: Document): void } = $props();
  let id = $state<string | undefined>(), name = $state(''), kind = $state<CustomAction['kind']>('jumpToSegment');
  let segmentId = $state(''), fieldId = $state(''), value = $state<unknown>(''), error = $state('');
  let active = $state(false), baseline = $state('');
  const field = $derived(fieldId ? design.fields.find(f => f.id === fieldId) : design.fields[0]);
  const signature = $derived(kind === 'jumpToSegment' ? JSON.stringify([id, kind, name, segmentId || design.segments[0]?.id]) : JSON.stringify([id, kind, name, field?.id, value]));
  const pending = $derived(active && signature !== baseline);
  $effect(() => { onPendingChange?.(pending); });
  $effect(() => registerSaveGuard?.(async () => { if (pending && !apply()) return false; await tick(); return true; }));
  onDestroy(() => onPendingChange?.(false));
  function actionSignature(a: CustomAction) { return a.kind === 'jumpToSegment' ? JSON.stringify([a.id, a.kind, a.name, a.segmentId]) : JSON.stringify([a.id, a.kind, a.name, a.fieldId, a.value]); }
  function select(a: CustomAction) { id = a.id; name = a.name; kind = a.kind; if (a.kind === 'jumpToSegment') segmentId = a.segmentId; else { fieldId = a.fieldId; value = copyJson(a.value); } baseline = actionSignature(a); active = true; error = ''; }
  function apply(): boolean {
    try {
      if (id && !design.actions.some(a => a.id === id)) throw new Error();
      const action: CustomAction = kind === 'jumpToSegment'
        ? { kind, id: id ?? freshId('action'), name, segmentId: segmentId || design.segments[0].id }
        : { kind, id: id ?? freshId('action'), name, fieldId: field?.id ?? '', value: $state.snapshot(value) as DataValue };
      onChange(setAction(design, action, id)); id = action.id; baseline = actionSignature(action); active = true; error = ''; return true;
    } catch { error = W.invalid; return false; }
  }
</script>
<details data-testid="u2-actions"><summary>{W.actions}</summary>
  <div class="row">{#each design.actions as a (a.id)}<button data-testid={`u2-action-select-${a.id}`} onclick={() => select(a)}>{a.name}</button>{/each}
    <button data-testid="u2-action-add" onclick={() => { id = undefined; name = ''; kind = 'jumpToSegment'; segmentId = ''; fieldId = ''; value = field?.default ?? ''; active = true; baseline = ''; }}>{W.addAction}</button>
  </div>
  <div class="row">
    <label>{W.actionName}<input data-testid="u2-action-name" maxlength="256" bind:value={name} oninput={() => active = true} /></label>
    <label>{W.type}<select data-testid="u2-action-kind" bind:value={kind} onchange={() => active = true}><option value="jumpToSegment">{W.jump}</option><option value="setField">{W.setField}</option></select></label>
    {#if kind === 'jumpToSegment'}<label>{W.jump}<select data-testid="u2-action-segment" bind:value={segmentId} onchange={() => active = true}>{#each design.segments as s, i (s.id)}<option value={s.id}>{s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}</option>{/each}</select></label>
    {:else}<label>{W.fields}<select data-testid="u2-action-field" value={field?.id} onchange={e => { active = true; fieldId = e.currentTarget.value; value = design.fields.find(f => f.id === fieldId)?.default ?? ''; }}>{#each design.fields as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
      {#if field}<ValueEditor {field} {value} document={design} testId="u2-action-value" onChange={v => { value = v; active = true; }} />{/if}
    {/if}
    <button data-testid="u2-action-apply" onclick={apply}>{W.apply}</button>
    <button data-testid="u2-action-cancel" onclick={() => { const saved = design.actions.find(a => a.id === id); if (saved) select(saved); else { id = undefined; name = ''; active = false; } error = ''; }}>{W.cancel}</button>
    {#if id}<button data-testid="u2-action-remove" onclick={() => { onChange({ ...design, actions: design.actions.filter(a => a.id !== id) }); id = undefined; name = ''; active = false; }}>{W.remove}</button>{/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
</details>
<style>
  .row { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: end; margin-top: var(--space-2); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); }
  summary { cursor: pointer; color: var(--text-2); } [role='alert'] { color: var(--error); }
</style>
