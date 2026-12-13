<script lang="ts">
  import { readPreference, writePreference } from '../../../lib/local-prefs.ts';
  import type { RundownItem } from '../../../lib/types.ts';
  import { variablesW as W } from '../../../wording/variables.ts';
  import SchemaForm from '../schema-form/SchemaForm.svelte';
  import { fieldsOf, type GddProperty } from '../schema-form/model.ts';
  import LinkedField from './LinkedField.svelte';
  let { item, schema, values = $bindable({}), errors, onChange, onFocusKey, onBlurKey }: { item: RundownItem; schema: GddProperty; values: Record<string, unknown>; errors: Record<string, string>; onChange: (key: string, value: unknown) => void; onFocusKey: (key: string) => void; onBlurKey: (key: string) => void } = $props();
  let open = $state(false);
  $effect(() => { open = readPreference(`more-fields.${item.id}`) ?? false; });
  function normalized(p: GddProperty): GddProperty {
    if (!Array.isArray(p.oneOf)) return p;
    const options = p.oneOf as { const?: unknown; title?: string }[];
    return { ...p, type: p.type ?? 'string', enum: options.map(o => o.const), gddOptions: { ...p.gddOptions, labels: Object.fromEntries(options.map(o => [String(o.const), o.title ?? String(o.const)])) } };
  }
  const properties = $derived(Object.fromEntries(Object.entries(schema.properties ?? {}).map(([k,p]) => [k, normalized(p)])));
  const visible = $derived(fieldsOf({ ...schema, properties: properties }));
  const hidden = $derived(fieldsOf({ ...schema, properties: Object.fromEntries(Object.entries(properties).filter(([,p]) => p.hidden === true).map(([k,p]) => [k,{ ...p, hidden: false }])) }));
  const count = $derived(hidden.filter(f => item.links[f.key]).length);
</script>
<SchemaForm fields={visible} bind:values {errors} {onChange} {onFocusKey} {onBlurKey}>
  {#snippet scalarField(field, set)}<LinkedField {field} {item} value={values[field.key]} error={errors[field.key]} onInput={set} onFocus={() => onFocusKey(field.key)} onBlur={() => onBlurKey(field.key)} />{/snippet}
</SchemaForm>
{#if hidden.length}
  <button class="more" onclick={() => { open = !open; writePreference(`more-fields.${item.id}`, open); }}>{open ? '▾' : '▸'} {W.MORE(hidden.length, count)}</button>
  {#if open}<SchemaForm fields={hidden} bind:values {errors} {onChange} {onFocusKey} {onBlurKey}>
    {#snippet scalarField(field, set)}<LinkedField {field} {item} value={values[field.key]} error={errors[field.key]} onInput={set} onFocus={() => onFocusKey(field.key)} onBlur={() => onBlurKey(field.key)} />{/snippet}
  </SchemaForm>{/if}
{/if}
<style>.more { display:block; width:100%; text-align:left; border:0; border-top:1px solid var(--border); border-radius:0; background:none; margin:18px 0 12px; padding:12px 0; color:var(--text-2); }</style>
