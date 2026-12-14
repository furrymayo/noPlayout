<script lang="ts">
  // One schema field (ADR 0140): text / multi-line / colour swatch + hex / path with the
  // assets hint / select / integer / number (raw text kept until it parses) / boolean switch.
  // Arrays and objects are `ArrayEditor` / a grouped `SchemaForm`. Unsupported kinds show the
  // read-only note, never JSON (UI.md §0.4). `onInput` fires on every change with the parsed
  // value; `onFocus` / `onBlur` let the panel hold remote changes to a focused field.
  import { data as W } from '../../../wording/data.ts';
  import { mediaW as MW } from '../../../wording/media.ts';
  import { normalizeWebAddress } from '../../../lib/media.ts';
  import MediaStatus from './MediaStatus.svelte';
  import { type FieldModel, parseNumber, textOf } from './model.ts';

  let {
    field,
    value,
    error = null,
    placeholder = '',
    compact = false,
    itemId,
    onInput,
    onFocus,
    onBlur,
  }: {
    field: FieldModel;
    value: unknown;
    error?: string | null;
    placeholder?: string;
    compact?: boolean;
    /** Only the open data panel supplies this; action forms and nested/compact fields never do. */
    itemId?: string;
    onInput: (value: unknown) => void;
    onFocus?: () => void;
    onBlur?: () => void;
  } = $props();

  // Numbers: the raw text stays as typed until it parses (ADR 0140).
  let raw = $state('');
  let rawFor = $state<unknown>(undefined);
  let localError = $state<string | null>(null);
  const numberText = $derived(rawFor === value ? raw : textOf(value));
  const shown = $derived(error ?? localError);
  const webImage = $derived(!!field.image && !compact && !!itemId && !!normalizeWebAddress(value));

  function numberInput(e: Event) {
    const text = (e.target as HTMLInputElement).value;
    raw = text;
    const r = parseNumber(text, field.kind === 'integer' ? 'integer' : 'number');
    if (r.error) {
      localError = r.error;
      rawFor = text;
      // Propagate invalid raw input too: the parent must cancel an older queued PATCH,
      // and action-form validation must not send the previous valid number.
      onInput(text);
      return;
    }
    localError = null;
    const next = r.empty ? undefined : r.value;
    rawFor = next;
    onInput(next);
  }

  const uid = Math.random().toString(36).slice(2, 7);
  const id = $derived(`f-${field.key.replace(/[^a-zA-Z0-9_-]/g, '_')}-${uid}`);
</script>

<div class="fld" class:compact data-testid="field-{field.key}" data-kind={field.kind}>
  {#if field.kind === 'boolean'}
    <label class="switch-row" for={id}>
      <span class="label-text">{field.label}</span>
      <input {id} type="checkbox" role="switch" class="switch" checked={value === true} aria-checked={value === true} onfocus={onFocus} onblur={onBlur}
        onchange={(e) => onInput((e.target as HTMLInputElement).checked)} />
    </label>
  {:else}
    <label class="label-text" for={id}>{field.label}</label>
    {#if field.kind === 'unsupported'}
      <div class="inp readonly">{W.UNSUPPORTED}</div>
    {:else if field.kind === 'select'}
      <select {id} value={textOf(value)} onfocus={onFocus} onblur={onBlur}
        onchange={(e) => {
          const text = (e.target as HTMLSelectElement).value;
          const opt = field.options?.find((o) => String(o.value) === text);
          onInput(opt ? opt.value : text);
        }}>
        {#if placeholder}<option value="">{placeholder}</option>{/if}
        {#each field.options ?? [] as o (String(o.value))}
          <option value={String(o.value)} selected={o.value === value}>{o.label}</option>
        {/each}
      </select>
    {:else if field.kind === 'multiline'}
      <textarea {id} rows="3" value={textOf(value)} {placeholder} maxlength={field.maxLength} onfocus={onFocus} onblur={onBlur}
        oninput={(e) => onInput((e.target as HTMLTextAreaElement).value)}></textarea>
    {:else if field.kind === 'integer' || field.kind === 'number'}
      <input {id} type="text" inputmode="decimal" class="num" value={numberText} {placeholder} onfocus={onFocus} onblur={onBlur} oninput={numberInput} />
    {:else if field.kind === 'color'}
      <div class="color-row">
        <input type="color" aria-label={field.label} value={/^#[0-9a-fA-F]{6}$/.test(textOf(value)) ? textOf(value) : '#000000'}
          onfocus={onFocus} onblur={onBlur} oninput={(e) => onInput((e.target as HTMLInputElement).value)} />
        <input {id} type="text" class="mono" value={textOf(value)} placeholder={placeholder || W.COLOR_HEX} maxlength="7" onfocus={onFocus} onblur={onBlur}
          oninput={(e) => onInput((e.target as HTMLInputElement).value)} />
      </div>
    {:else}
      <input {id} type="text" value={textOf(value)} {placeholder} maxlength={field.maxLength} onfocus={onFocus} onblur={onBlur}
        oninput={(e) => onInput((e.target as HTMLInputElement).value)} />
      {#if field.kind === 'path' && !field.image && !compact}<div class="hint">{W.PATH_HINT}</div>{/if}
    {/if}
  {/if}
  {#if field.image && !compact && !webImage}<div class="hint">{MW.IMAGE_HINT}</div>{/if}
  {#if webImage && itemId}<MediaStatus {itemId} fieldKey={field.key} label={field.label} {value} />{/if}
  {#if shown}<div class="error" data-testid="field-error">{shown}</div>{/if}
  {#if field.description && !compact && !webImage}<div class="hint">{field.description}</div>{/if}
</div>

<style>
  .fld {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .label-text {
    font-size: var(--size-small);
    color: var(--text-2);
    margin-bottom: 6px;
  }
  input,
  select,
  textarea {
    width: 100%;
  }
  textarea {
    height: auto;
    padding: 8px 12px;
    resize: vertical;
  }
  .compact input,
  .compact select {
    height: var(--control-height);
    font-size: var(--size-body);
  }
  .inp.readonly {
    height: var(--input-height);
    display: flex;
    align-items: center;
    padding: 0 12px;
    border: 1px dashed var(--border-strong);
    border-radius: var(--radius-control);
    color: var(--text-3);
    font-size: var(--size-small);
  }
  .switch-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: var(--input-height);
  }
  .switch-row .label-text {
    margin: 0;
  }
  .switch {
    appearance: none;
    width: 38px;
    height: 22px;
    border-radius: 11px;
    background: var(--border-strong);
    border: none;
    position: relative;
    cursor: pointer;
    padding: 0;
    flex: none;
  }
  .switch::after {
    content: '';
    position: absolute;
    left: 3px;
    top: 3px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: left var(--transition);
  }
  .switch:checked {
    background: var(--focus);
  }
  .switch:checked::after {
    left: 19px;
  }
  .color-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .color-row input[type='color'] {
    width: 38px;
    padding: 2px;
    flex: none;
  }
  .hint {
    margin-top: 4px;
    font-size: var(--size-small);
    color: var(--text-3);
  }
  .error {
    margin-top: 4px;
    font-size: var(--size-small);
    color: var(--error);
  }
</style>
