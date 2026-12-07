<script lang="ts">
  // The array editor (ADR 0132): rows of strings or of one-level objects, with add, remove and
  // reorder. Every change hands the whole array back (the engine takes the field as a unit).
  import { data as W } from '../../../wording/data.ts';
  import Field from './Field.svelte';
  import { type FieldModel, newRow } from './model.ts';

  let {
    field,
    value,
    onInput,
    onFocus,
    onBlur,
  }: {
    field: FieldModel;
    value: unknown;
    onInput: (value: unknown[]) => void;
    onFocus?: () => void;
    onBlur?: () => void;
  } = $props();

  const rows = $derived(Array.isArray(value) ? (value as unknown[]) : []);
  const item = $derived(field.item);

  function set(i: number, next: unknown) {
    const copy = rows.slice();
    copy[i] = next;
    onInput(copy);
  }
  function setKey(i: number, key: string, next: unknown) {
    const row = rows[i] && typeof rows[i] === 'object' ? { ...(rows[i] as Record<string, unknown>) } : {};
    row[key] = next;
    set(i, row);
  }
  function add() {
    onInput([...rows, newRow(item)]);
  }
  function remove(i: number) {
    onInput(rows.filter((_, j) => j !== i));
  }
  function move(i: number, d: -1 | 1) {
    const j = i + d;
    if (j < 0 || j >= rows.length) return;
    const copy = rows.slice();
    [copy[i], copy[j]] = [copy[j], copy[i]];
    onInput(copy);
  }
</script>

<div class="array" data-testid="array-{field.key}">
  <div class="label-text">{field.label}</div>
  {#each rows as row, i (i)}
    <div class="row">
      <div class="cells" class:object={item?.kind === 'object'}>
        {#if item?.kind === 'object'}
          {#each item.fields ?? [] as f (f.key)}
            <Field field={f} value={(row as Record<string, unknown> | null)?.[f.key]} compact {onFocus} {onBlur} onInput={(v) => setKey(i, f.key, v)} />
          {/each}
        {:else if item}
          <Field field={{ ...item, key: `${field.key}-${i}`, label: `${field.label} ${i + 1}` }} value={row} compact {onFocus} {onBlur} onInput={(v) => set(i, v)} />
        {/if}
      </div>
      <div class="tools">
        <button type="button" class="quiet" title={W.MOVE_UP} aria-label={W.MOVE_UP} disabled={i === 0} onclick={() => move(i, -1)}>↑</button>
        <button type="button" class="quiet" title={W.MOVE_DOWN} aria-label={W.MOVE_DOWN} disabled={i === rows.length - 1} onclick={() => move(i, 1)}>↓</button>
        <button type="button" class="quiet" onclick={() => remove(i)}>{W.REMOVE_ROW}</button>
      </div>
    </div>
  {/each}
  <div><button type="button" onclick={add} data-testid="add-row">{W.ADD_ROW}</button></div>
</div>

<style>
  .array {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .label-text {
    font-size: var(--size-small);
    color: var(--text-2);
  }
  .row {
    display: flex;
    gap: 12px;
    align-items: flex-end;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface-2);
  }
  .cells {
    flex: 1;
    display: grid;
    gap: 10px;
  }
  .cells.object {
    grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  }
  .tools {
    display: flex;
    gap: 4px;
    flex: none;
  }
  .tools button {
    height: var(--control-height);
    padding: 0 8px;
    font-size: var(--size-small);
    color: var(--text-2);
  }
</style>
