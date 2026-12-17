<script lang="ts">
  import type { Document, ScalarSpec } from '../../../shared/designed';
  import { enumValues } from './model';
  import { panels as W } from '../../wording/edit-panels';
  import { choiceLabel } from '../../wording/edit-canvas';
  let { spec, value, document: design, testId, label = W.defaultValue, onChange }: {
    spec: ScalarSpec | { kind: keyof typeof enumValues }; value: unknown; document: Document;
    testId: string; label?: string; onChange(value: unknown): void;
  } = $props();
</script>
<label class="value">
  <span>{label}</span>
  {#if spec.kind === 'boolean'}
    <input type="checkbox" data-testid={testId} checked={value === true} onchange={e => onChange(e.currentTarget.checked)} />
  {:else if spec.kind === 'choice'}
    <select data-testid={testId} value={String(value ?? '')} onchange={e => onChange(e.currentTarget.value)}>
      {#each spec.choices as c, i (`${i}-${c.value}`)}<option value={c.value}>{c.label}</option>{/each}
    </select>
  {:else if spec.kind === 'image'}
    <select data-testid={testId} value={String(value ?? '')} onchange={e => onChange(e.currentTarget.value)}>
      <option value="">{W.none}</option>
      {#each Object.keys(design.assets).filter(h => design.assets[h].mediaType.startsWith('image/')) as h, i (h)}<option value={h}>{W.kinds.image} {i + 1}</option>{/each}
    </select>
  {:else if spec.kind in enumValues}
    <select data-testid={testId} value={String(value ?? '')} onchange={e => onChange(e.currentTarget.value)}>
      {#each enumValues[spec.kind as keyof typeof enumValues] as v (v)}<option value={v}>{choiceLabel(v)}</option>{/each}
    </select>
  {:else if spec.kind === 'text' && spec.multiline}
    <textarea data-testid={testId} value={String(value ?? '')} maxlength="65536" oninput={e => onChange(e.currentTarget.value)}></textarea>
  {:else if spec.kind === 'number'}
    <input data-testid={testId} inputmode="decimal" value={String(value ?? '')} oninput={e => { const raw = e.currentTarget.value; onChange(raw.trim() !== '' && Number.isFinite(Number(raw)) ? Number(raw) : raw); }} />
  {:else}
    <input data-testid={testId} value={String(value ?? '')} maxlength="65536" oninput={e => onChange(e.currentTarget.value)} />
  {/if}
</label>
<style>
  .value { display: flex; flex-direction: column; gap: var(--space-1); min-width: 0; color: var(--text-2); font-size: var(--size-small); }
  input, select, textarea { min-width: 0; width: 100%; }
  input[type='checkbox'] { width: var(--control-height); }
  textarea { padding: var(--space-2); height: 76px; resize: vertical; }
</style>
