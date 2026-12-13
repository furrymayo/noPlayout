<script lang="ts">
  import type { CustomAction, DataValue, Document } from '../../../shared/designed';
  import { panels as W } from '../../wording/edit-panels';
  import { freshId, setAction } from '../fields/model';
  import ValueEditor from '../fields/ValueEditor.svelte';
  let { document: design, onChange }: { document: Document; onChange(next: Document): void } = $props();
  let id = $state<string | undefined>(), name = $state(''), kind = $state<CustomAction['kind']>('jumpToSegment');
  let segmentId = $state(''), fieldId = $state(''), value = $state<unknown>(''), error = $state('');
  const field = $derived(design.fields.find(f => f.id === fieldId) ?? design.fields[0]);
  function select(a: CustomAction) { id = a.id; name = a.name; kind = a.kind; if (a.kind === 'jumpToSegment') segmentId = a.segmentId; else { fieldId = a.fieldId; value = structuredClone(a.value); } error = ''; }
  function apply() {
    try {
      const action: CustomAction = kind === 'jumpToSegment'
        ? { kind, id: id ?? freshId('action'), name, segmentId: segmentId || design.segments[0].id }
        : { kind, id: id ?? freshId('action'), name, fieldId: field?.id ?? '', value: $state.snapshot(value) as DataValue };
      onChange(setAction(design, action, id)); id = action.id; error = '';
    } catch { error = W.invalid; }
  }
</script>
<details data-testid="u2-actions"><summary>{W.actions}</summary>
  <div class="row">{#each design.actions as a (a.id)}<button data-testid={`u2-action-select-${a.id}`} onclick={() => select(a)}>{a.name}</button>{/each}
    <button data-testid="u2-action-add" onclick={() => { id = undefined; name = ''; kind = 'jumpToSegment'; segmentId = ''; fieldId = ''; value = field?.default ?? ''; }}>{W.addAction}</button>
  </div>
  <div class="row">
    <label>{W.actionName}<input data-testid="u2-action-name" maxlength="256" bind:value={name} /></label>
    <label>{W.type}<select data-testid="u2-action-kind" bind:value={kind}><option value="jumpToSegment">{W.jump}</option><option value="setField">{W.setField}</option></select></label>
    {#if kind === 'jumpToSegment'}<label>{W.jump}<select data-testid="u2-action-segment" bind:value={segmentId}>{#each design.segments as s, i (s.id)}<option value={s.id}>{s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}</option>{/each}</select></label>
    {:else}<label>{W.fields}<select data-testid="u2-action-field" value={field?.id} onchange={e => { fieldId = e.currentTarget.value; value = design.fields.find(f => f.id === fieldId)?.default ?? ''; }}>{#each design.fields as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
      {#if field}<ValueEditor {field} {value} document={design} testId="u2-action-value" onChange={v => value = v} />{/if}
    {/if}
    <button data-testid="u2-action-apply" onclick={apply}>{W.apply}</button>
    {#if id}<button data-testid="u2-action-remove" onclick={() => { onChange({ ...design, actions: design.actions.filter(a => a.id !== id) }); id = undefined; name = ''; }}>{W.remove}</button>{/if}
  </div>
  {#if error}<p role="alert">{error}</p>{/if}
</details>
<style>
  .row { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: end; margin-top: var(--space-2); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); }
  summary { cursor: pointer; color: var(--text-2); } [role='alert'] { color: var(--error); }
</style>
