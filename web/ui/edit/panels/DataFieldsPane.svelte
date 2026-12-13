<script lang="ts">
  import { onDestroy } from 'svelte';
  import { gddSchema, propertyKinds, type DataValue, type Document, type Field, type Property, type ScalarSpec } from '../../../shared/designed';
  import type { DataFieldsPaneProps } from '../../../shared/editor-ui';
  import { panels as W } from '../../wording/edit-panels';
  import { addField, bindField, changeField, compatibleFields, fieldSpec, freshId, makeSpec, removeField, scalarDefault } from '../fields/model';
  import ValueEditor from '../fields/ValueEditor.svelte';
  import { Operation } from '../library/operation';
  import { previewIdentity } from '../timeline/preview';
  let { draft, selection, service, data, preview, onSelectionChange, onDocumentChange, onPreviewData, onPreviewCommand }: DataFieldsPaneProps = $props();
  let edit = $state<Field>(); let error = $state(''); let kind = $state<Field['kind']>('text');
  let bindElement = $state(''); let bindProperty = $state<Property>('text'); let bindId = $state(''); let bindIndex = $state('0');
  let busy = $state(false); const operation = new Operation();
  const selected = $derived(draft.document.fields.find(f => f.id === selection.fieldId) ?? draft.document.fields[0]);
  const element = $derived(draft.document.elements.find(e => e.id === (bindElement || selection.elementIds[0])));
  const properties = $derived(element ? Object.keys(propertyKinds(element)) as Property[] : []);
  const property = $derived(properties.includes(bindProperty) ? bindProperty : properties[0]);
  const bindingFields = $derived(element && property ? compatibleFields(draft.document, element.id, property) : []);
  $effect(() => { const _identity = [draft.document.id, draft.editSequence, draft.documentRevision]; edit = selected ? structuredClone($state.snapshot(selected)) : undefined; error = ''; });
  // TODO(M5-usopp-link-warning): E's read-only link-impact service and U1 Save hook
  // are not in the frozen seam. Wire UI.md §3.6 via the reviewed local adapter;
  // never infer show-link compatibility or persist show variables here.
  onDestroy(() => operation.cancel());
  function commit(next: Document) { onDocumentChange(next, { transactionId: freshId('fields') }); error = ''; }
  function attempt(work: () => Document) { try { commit(work()); } catch { error = W.invalid; } }
  function setSpec(spec: ScalarSpec) {
    if (!edit) return;
    const base = { id: edit.id, label: edit.label, required: edit.required };
    edit = (edit.kind === 'list' ? { ...base, kind: 'list', items: spec, default: edit.default } : { ...base, ...spec, default: edit.default }) as Field;
  }
  function switchKind(next: Field['kind']) {
    if (!edit) return; const spec = makeSpec(next === 'list' ? 'text' : next);
    edit = { id: edit.id, label: edit.label, required: edit.required, ...(next === 'list' ? { kind: next, items: spec, default: [scalarDefault(spec, draft.document)] } : { ...spec, default: scalarDefault(spec, draft.document) }) } as Field;
  }
  async function upload(file: File | undefined) {
    if (!file || busy) return; if (file.size > 16777216) { error = W.uploadFailed; return; }
    const id = draft.document.id, sequence = draft.editSequence; busy = true;
    try {
      const result = await operation.run(signal => service.assetUpload({ body: { file }, signal }));
      if (draft.document.id !== id || draft.editSequence !== sequence) return;
      if (!result.ok || !result.value.asset.mediaType.startsWith('image/')) { error = W.uploadFailed; return; }
      commit({ ...draft.document, assets: { ...draft.document.assets, [result.value.hash]: result.value.asset } });
    } catch { if (draft.document.id === id) error = W.uploadFailed; } finally { busy = false; }
  }
</script>
<section class="panel" aria-label={W.fields} data-testid="u2-data-fields">
  <h2>{W.fields}</h2>
  <ul class="fields">
    {#each draft.document.fields as f (f.id)}
      <li><button class:chosen={selected?.id === f.id} data-testid={`u2-field-select-${f.id}`} onclick={() => onSelectionChange({ ...selection, fieldId: f.id })}>{f.label} <span>{W.kinds[f.kind]}</span></button></li>
    {/each}
  </ul>
  <div class="row"><select aria-label={W.type} data-testid="u2-field-new-kind" bind:value={kind}>{#each Object.entries(W.kinds) as [value, label] (value)}<option {value}>{label}</option>{/each}</select>
    <button data-testid="u2-field-add" onclick={() => attempt(() => addField(draft.document, W.newField, kind))}>{W.addField}</button></div>
  {#if edit && selected}
    {@const spec = fieldSpec(edit)}
    <div class="editor" data-testid="u2-field-editor">
      <label>{W.name}<input data-testid="u2-field-label" maxlength="256" bind:value={edit.label} /></label>
      <label>{W.type}<select data-testid="u2-field-kind" value={edit.kind} onchange={e => switchKind(e.currentTarget.value as Field['kind'])}>{#each Object.entries(W.kinds) as [value, label] (value)}<option {value}>{label}</option>{/each}</select></label>
      <ValueEditor field={edit} value={edit.default} document={draft.document} testId="u2-field-default" onChange={v => { if (edit) edit = { ...edit, default: v as DataValue } as Field; }} />
      <details data-testid="u2-field-advanced"><summary>{W.advanced}</summary>
        <label>{W.fieldId}<input data-testid="u2-field-id" maxlength="128" bind:value={edit.id} /></label>
        <label>{W.gddType}<output data-testid="u2-field-gdd">{gddSchema({ ...draft.document, fields: [edit] }).properties[edit.id]?.gddType ?? gddSchema({ ...draft.document, fields: [edit] }).properties[edit.id]?.items?.gddType ?? '—'}</output></label>
        <label class="row"><input type="checkbox" data-testid="u2-field-required" bind:checked={edit.required} />{W.required}</label>
        {#if edit.kind === 'list'}<label>{W.itemType}<select data-testid="u2-field-item-kind" value={edit.items.kind} onchange={e => setSpec(makeSpec(e.currentTarget.value as ScalarSpec['kind']))}>{#each Object.entries(W.kinds).filter(([k]) => k !== 'list') as [value, label] (value)}<option {value}>{label}</option>{/each}</select></label>{/if}
        {#if spec.kind === 'number'}
          <label>{W.min}<input data-testid="u2-field-min" value={spec.min ?? ''} oninput={e => setSpec({ ...spec, min: e.currentTarget.value === '' ? undefined : Number(e.currentTarget.value) })} /></label>
          <label>{W.max}<input data-testid="u2-field-max" value={spec.max ?? ''} oninput={e => setSpec({ ...spec, max: e.currentTarget.value === '' ? undefined : Number(e.currentTarget.value) })} /></label>
        {:else if spec.kind === 'text'}<label class="row"><input type="checkbox" data-testid="u2-field-multiline" checked={spec.multiline} onchange={e => setSpec({ ...spec, multiline: e.currentTarget.checked })} />{W.multiline}</label>
        {:else if spec.kind === 'choice'}
          <fieldset><legend>{W.choices}</legend>
            {#each spec.choices as c, i (i)}<div class="choice"><label>{W.value}<input data-testid={`u2-choice-value-${i}`} value={c.value} oninput={e => setSpec({ ...spec, choices: spec.choices.map((v, n) => n === i ? { ...v, value: e.currentTarget.value } : v) })} /></label><label>{W.label}<input data-testid={`u2-choice-label-${i}`} value={c.label} oninput={e => setSpec({ ...spec, choices: spec.choices.map((v, n) => n === i ? { ...v, label: e.currentTarget.value } : v) })} /></label><button data-testid={`u2-choice-remove-${i}`} onclick={() => setSpec({ ...spec, choices: spec.choices.filter((_v, n) => n !== i) })}>{W.remove}</button></div>{/each}
            <button data-testid="u2-choice-add" onclick={() => setSpec({ ...spec, choices: [...spec.choices, { value: `option${spec.choices.length + 1}`, label: `${spec.choices.length + 1}` }] })}>{W.add}</button>
          </fieldset>
        {/if}
      </details>
      <div class="row"><button data-testid="u2-field-apply" onclick={() => edit && selected && attempt(() => changeField(draft.document, selected.id, $state.snapshot(edit!)))}>{W.apply}</button><button data-testid="u2-field-remove" onclick={() => selected && attempt(() => removeField(draft.document, selected.id))}>{W.remove}</button></div>
    </div>
  {/if}
  <details data-testid="u2-bindings"><summary>🔗 {W.binding}</summary>
    <label>{W.element}<select data-testid="u2-binding-element" value={element?.id ?? ''} onchange={e => bindElement = e.currentTarget.value}>{#each draft.document.elements as e (e.id)}<option value={e.id}>{e.name}</option>{/each}</select></label>
    <label>{W.property}<select data-testid="u2-binding-property" value={property} onchange={e => bindProperty = e.currentTarget.value as Property}>{#each properties as p (p)}<option value={p}>{p}</option>{/each}</select></label>
    <label>{W.fields}<select data-testid="u2-binding-field" bind:value={bindId}><option value="">{W.none}</option>{#each draft.document.fields.filter(f => bindingFields.includes(f.id)) as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
    {#if draft.document.fields.find(f => f.id === bindId)?.kind === 'list'}<label>{W.itemIndex}<input data-testid="u2-binding-index" bind:value={bindIndex} /></label>{/if}
    <button data-testid="u2-binding-apply" disabled={!element || !property} onclick={() => element && property && attempt(() => bindField(draft.document, element.id, property, bindId || undefined, draft.document.fields.find(f => f.id === bindId)?.kind === 'list' ? Number(bindIndex) : undefined))}>{W.apply}</button>
  </details>
  <label class="file">{W.chooseImage}<input data-testid="u2-field-image-upload" type="file" accept="image/png,image/jpeg,image/webp" disabled={busy} onchange={e => { void upload(e.currentTarget.files?.[0]); e.currentTarget.value = ''; }} /></label>
  {#if draft.document.actions.length}<footer data-testid="u2-field-actions">{#each draft.document.actions as a (a.id)}<button data-testid={`u2-field-action-${a.id}`} disabled={!previewIdentity(draft, preview)} onclick={() => { const identity = previewIdentity(draft, preview); if (!identity) return; if (a.kind === 'jumpToSegment') onPreviewCommand({ ...identity, kind: 'play', segmentId: a.segmentId }); else onPreviewData({ ...data, [a.fieldId]: a.value }); }}>{a.name}</button>{/each}</footer>{/if}
  {#if error}<p role="alert" data-testid="u2-fields-error">{error}</p>{/if}
</section>
<style>
  .panel { min-width: 0; height: 100%; overflow: auto; padding: var(--space-4); background: var(--surface-1); }
  h2 { margin: 0 0 var(--space-3); font-size: var(--size-label); text-transform: uppercase; letter-spacing: var(--tracking-label); color: var(--text-3); }
  .fields { list-style: none; margin: 0 0 var(--space-2); padding: 0; }
  .fields button { width: 100%; display: flex; justify-content: space-between; height: auto; min-height: var(--control-height); text-align: left; }
  .fields span { color: var(--text-2); }
  .chosen { outline: 2px solid var(--focus); outline-offset: -2px; }
  .row { display: flex; gap: var(--space-2); align-items: center; flex-wrap: wrap; }
  .editor, details, footer { display: flex; flex-direction: column; gap: var(--space-2); margin-top: var(--space-3); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); min-width: 0; }
  input, select { min-width: 0; max-width: 100%; width: 100%; }
  input[type='checkbox'] { width: var(--control-height); }
  .choice { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-1); }
  fieldset { min-width: 0; border: 1px solid var(--border); padding: var(--space-2); }
  summary { cursor: pointer; color: var(--text-2); }
  .file { margin-top: var(--space-3); } .file input { height: auto; padding: var(--space-2); }
  [role='alert'] { color: var(--error); font-size: var(--size-small); }
</style>
