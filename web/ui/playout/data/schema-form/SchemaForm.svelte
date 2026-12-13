<script lang="ts">
  // The schema-generated form (ADR 0140): a grid of fields from `fieldsOf(schema)`, objects
  // grouped one level deep, arrays through the editor. `values` is bound; `onChange(key,
  // value)` fires per field for the panel's debounced PATCH. Serves the data panel and the
  // custom-action payload forms (strip and panel).
  import type { Snippet } from 'svelte';
  import ArrayEditor from './ArrayEditor.svelte';
  import Field from './Field.svelte';
  import type { FieldModel } from './model.ts';

  let {
    fields,
    values = $bindable({}),
    errors = {},
    placeholder = '',
    compact = false,
    onChange,
    onFocusKey,
    onBlurKey,
    scalarField,
  }: {
    fields: FieldModel[];
    values: Record<string, unknown>;
    errors?: Record<string, string>;
    placeholder?: string;
    compact?: boolean;
    scalarField?: Snippet<[FieldModel, (value: unknown) => void]>;
    onChange?: (key: string, value: unknown) => void;
    onFocusKey?: (key: string) => void;
    onBlurKey?: (key: string) => void;
  } = $props();

  function set(key: string, value: unknown) {
    values[key] = value;
    onChange?.(key, value);
  }
  function setInner(key: string, inner: string, value: unknown) {
    const obj = values[key] && typeof values[key] === 'object' ? { ...(values[key] as Record<string, unknown>) } : {};
    obj[inner] = value;
    set(key, obj);
  }
</script>

<div class="grid" class:compact data-testid="schema-form">
  {#each fields as f (f.key)}
    {#if f.kind === 'array'}
      <div class="wide">
        <ArrayEditor field={f} value={values[f.key]} onInput={(v) => set(f.key, v)} onFocus={() => onFocusKey?.(f.key)} onBlur={() => onBlurKey?.(f.key)} />
        {#if errors[f.key]}<div class="error">{errors[f.key]}</div>{/if}
      </div>
    {:else if f.kind === 'object'}
      <fieldset class="wide group">
        <legend>{f.label}</legend>
        <div class="grid">
          {#each f.fields ?? [] as inner (inner.key)}
            <Field field={inner} value={(values[f.key] as Record<string, unknown> | undefined)?.[inner.key]} {compact}
              onInput={(v) => setInner(f.key, inner.key, v)} onFocus={() => onFocusKey?.(f.key)} onBlur={() => onBlurKey?.(f.key)} />
          {/each}
        </div>
      </fieldset>
    {:else}
      <div class:wide={f.kind === 'multiline'}>
        {#if scalarField}{@render scalarField(f, (value) => set(f.key, value))}{:else}
        <Field field={f} value={values[f.key]} error={errors[f.key] ?? null} {placeholder} {compact}
          onInput={(v) => set(f.key, v)} onFocus={() => onFocusKey?.(f.key)} onBlur={() => onBlurKey?.(f.key)} />
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 14px 20px;
  }
  .grid.compact {
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 10px 14px;
  }
  .wide {
    grid-column: 1 / -1;
  }
  .group {
    margin: 0;
    padding: 12px 14px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
  }
  legend {
    padding: 0 6px;
    font-size: var(--size-small);
    color: var(--text-2);
  }
  .error {
    margin-top: 4px;
    font-size: var(--size-small);
    color: var(--error);
  }
</style>
