<script lang="ts">
  import type { Document, Field } from '../../../shared/designed';
  import ScalarInput from './ScalarInput.svelte';
  import { scalarDefault } from './model';
  import { panels as W } from '../../wording/edit-panels';
  let { field, value, document: design, testId, onChange }: { field: Field; value: unknown; document: Document; testId: string; onChange(value: unknown): void } = $props();
  const items = $derived(Array.isArray(value) ? value : []);
  function item(index: number, value: unknown) { const next = [...items]; next[index] = value; onChange(next); }
</script>
{#if field.kind === 'list'}
  <div class="list" data-testid={testId}>
    {#each items as value, index (index)}
      <div class="row">
        <ScalarInput spec={field.items} {value} document={design} label={`${W.itemIndex} ${index + 1}`} testId={`${testId}-${index}`} onChange={value => item(index, value)} />
        <button data-testid={`${testId}-remove-${index}`} onclick={() => onChange(items.filter((_v, i) => i !== index))}>{W.remove}</button>
      </div>
    {/each}
    <button data-testid={`${testId}-add`} disabled={items.length >= 4096} onclick={() => field.kind === 'list' && onChange([...items, scalarDefault(field.items, design)])}>{W.addItem}</button>
  </div>
{:else}
  <ScalarInput spec={field} {value} document={design} {testId} {onChange} />
{/if}
<style>
  .list { display: flex; flex-direction: column; gap: var(--space-2); }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--space-1); align-items: end; }
</style>
