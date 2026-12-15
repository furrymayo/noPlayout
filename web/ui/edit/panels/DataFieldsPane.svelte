<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { gddSchema, propertyKinds, type DataValue, type Document, type Field, type Property, type ScalarSpec } from '../../../shared/designed';
  import type { FieldsProps } from './interfaces';
  import { panels as W } from '../../wording/edit-panels';
  import { propertyLabels } from '../../wording/edit-canvas';
  import { addField, bindField, changeField, compatibleFields, fieldSpec, freshId, makeSpec, removeField, scalarDefault } from '../fields/model';
  import ValueEditor from '../fields/ValueEditor.svelte';
  import { Operation } from '../library/operation';
  import { previewIdentity } from '../timeline/preview';
  import FieldLinkTag from '../fields/FieldLinkTag.svelte';
  import LinkReview from '../fields/LinkReview.svelte';
  import FilePicker from '../FilePicker.svelte';
  import { inlineBreak, type LinkImpact, type RegisterSaveGuard } from '../fields/links';
  let { draft, selection, service, data, preview, onSelectionChange, onDocumentChange, onPreviewData, onPreviewCommand, linkService, registerSaveGuard, onPendingChange }: FieldsProps = $props();
  let linkReport = $state<LinkImpact>();
  let renamedFields = $state<Record<string, string>>({});
  const savedIdentity = $derived(`${draft.document.id}:${draft.documentRevision}`);
  $effect(() => { const _savedIdentity = savedIdentity; renamedFields = {}; });
  function sourceField(id: string) { return Object.hasOwn(renamedFields, id) ? renamedFields[id] : id; }
  let edit = $state<Field>(); let error = $state(''); let kind = $state<Field['kind']>('text');
  let bindElement = $state(''); let bindProperty = $state<Property>('text'); let bindId = $state(''); let bindIndex = $state('0');
  let busy = $state(false); const operation = new Operation(); let disposed = false;
  const selected = $derived(draft.document.fields.find(f => f.id === selection.fieldId) ?? draft.document.fields[0]);
  const element = $derived(draft.document.elements.find(e => e.id === (bindElement || selection.elementIds[0])) ?? draft.document.elements[0]);
  const properties = $derived(element ? Object.keys(propertyKinds(element)) as Property[] : []);
  function propertyLabel(p: Property) { return p === 'width' ? 'Width' : p === 'height' ? 'Height' : propertyLabels[p] ?? p; }
  const property = $derived(properties.includes(bindProperty) ? bindProperty : properties[0]);
  const bindingFields = $derived(element && property ? compatibleFields(draft.document, element.id, property) : []);
  let fieldBasis = '';
  $effect(() => {
    const basis = JSON.stringify([draft.document.id, draft.documentRevision, selected]);
    if (fieldBasis === basis) return;
    fieldBasis = basis; edit = selected ? structuredClone($state.snapshot(selected)) : undefined; error = '';
  });
  const candidate = $derived.by(() => { if (!selected || !edit) return draft.document; try { return changeField(draft.document, selected.id, edit); } catch { return draft.document; } });
  const fieldBreaks = $derived(linkReport?.breaks.filter(use => use.fieldId === sourceField(selected?.id ?? '')) ?? []);
  const pending = $derived(!!edit && !!selected && JSON.stringify(edit) !== JSON.stringify(selected));
  let linkGuard: (() => Promise<boolean>) | undefined;
  const collectLinkGuard: RegisterSaveGuard = guard => { linkGuard = guard; return () => { if (linkGuard === guard) linkGuard = undefined; }; };
  $effect(() => { onPendingChange?.(pending); });
  $effect(() => registerSaveGuard?.(async () => {
    const identity = savedIdentity;
    if (pending && !applyField()) return false;
    await tick();
    if (disposed || savedIdentity !== identity) return false;
    const confirmed = linkGuard ? await linkGuard() : true;
    return confirmed && !disposed && savedIdentity === identity;
  }));
  onDestroy(() => { disposed = true; operation.cancel(); onPendingChange?.(false); });
  function applyField(): boolean { if (!edit || !selected) return true; try { commit(changeField(draft.document, selected.id, $state.snapshot(edit))); return true; } catch { error = W.invalid; return false; } }
  function selectField(id: string) { if (!pending || applyField()) onSelectionChange({ ...selection, fieldId: id }); }
  function commit(next: Document) {
    const current = selected, replacement = edit;
    const renamedTo = current && replacement && current.id !== replacement.id && !next.fields.some(f => f.id === current.id) && next.fields.some(f => f.id === replacement.id) ? replacement.id : undefined;
    if (renamedTo && current) renamedFields = { ...renamedFields, [renamedTo]: sourceField(current.id) };
    onDocumentChange(next, { transactionId: freshId('fields') });
    if (renamedTo) onSelectionChange({ ...selection, fieldId: renamedTo });
    error = '';
  }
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
  <LinkReview document={draft.document} {candidate} service={linkService} onReport={next => linkReport = next} registerSaveGuard={collectLinkGuard} />
  <ul class="fields">
    {#each draft.document.fields as f (f.id)}
      <li><button class:chosen={selected?.id === f.id} data-testid={`u2-field-select-${f.id}`} onclick={() => selectField(f.id)}>{f.label} <span>{W.kinds[f.kind]}</span></button><FieldLinkTag uses={linkReport?.uses.filter(use => use.fieldId === sourceField(f.id)) ?? []} fieldId={f.id} /></li>
    {/each}
  </ul>
  <div class="row"><select aria-label={W.type} data-testid="u2-field-new-kind" bind:value={kind}>{#each Object.entries(W.kinds) as [value, label] (value)}<option {value}>{label}</option>{/each}</select>
    <button data-testid="u2-field-add" onclick={() => attempt(() => addField(draft.document, W.newField, kind))}>{W.addField}</button></div>
  {#if edit && selected}
    {@const spec = fieldSpec(edit)}
    <div class="editor" data-testid="u2-field-editor">
      <label>{W.name}<input data-testid="u2-field-label" maxlength="256" bind:value={edit.label} /></label>
      <label>{W.type}<select data-testid="u2-field-kind" value={edit.kind} onchange={e => switchKind(e.currentTarget.value as Field['kind'])}>{#each Object.entries(W.kinds) as [value, label] (value)}<option {value}>{label}</option>{/each}</select></label>
      {#if fieldBreaks.some(use => use.control === 'kind')}<p class="link-warning" data-testid="u2-link-inline-kind">{inlineBreak(fieldBreaks.filter(use => use.control === 'kind'))}</p>{/if}
      <ValueEditor field={edit} value={edit.default} document={draft.document} testId="u2-field-default" onChange={v => { if (edit) edit = { ...edit, default: v as DataValue } as Field; }} />
      {#if spec.kind==='image'}<div class="file"><FilePicker testId="u2-field-image-upload" label={W.addGraphicImage} accept="image/png,image/jpeg,image/webp" disabled={busy} onFiles={files=>{void upload(files[0]);}} /></div>{/if}
      <details data-testid="u2-field-advanced"><summary>{W.advanced}</summary>
        <label>{W.fieldId}<input data-testid="u2-field-id" maxlength="128" bind:value={edit.id} /></label>
        <FieldLinkTag uses={linkReport?.uses.filter(use => use.fieldId === sourceField(selected?.id ?? '')) ?? []} fieldId={`${selected.id}-advanced`} advanced />
        {#if fieldBreaks.some(use => use.control === 'id')}<p class="link-warning" data-testid="u2-link-inline-id">{inlineBreak(fieldBreaks.filter(use => use.control === 'id'))}</p>{/if}
        <div class="advanced-meta"><label>{W.gddType}<output data-testid="u2-field-gdd">{gddSchema({ ...draft.document, fields: [edit] }).properties[edit.id]?.gddType ?? gddSchema({ ...draft.document, fields: [edit] }).properties[edit.id]?.items?.gddType ?? '—'}</output></label>
        <label class="row"><input type="checkbox" data-testid="u2-field-required" bind:checked={edit.required} />{W.required}</label></div>
        {#if edit.kind === 'list'}<label>{W.itemType}<select data-testid="u2-field-item-kind" value={edit.items.kind} onchange={e => setSpec(makeSpec(e.currentTarget.value as ScalarSpec['kind']))}>{#each Object.entries(W.kinds).filter(([k]) => k !== 'list') as [value, label] (value)}<option {value}>{label}</option>{/each}</select></label>{/if}
        {#if spec.kind === 'number'}
          <div class="choice">
          <label>{W.min}<input data-testid="u2-field-min" value={spec.min ?? ''} oninput={e => setSpec({ ...spec, min: e.currentTarget.value === '' ? undefined : Number(e.currentTarget.value) })} /></label>
          <label>{W.max}<input data-testid="u2-field-max" value={spec.max ?? ''} oninput={e => setSpec({ ...spec, max: e.currentTarget.value === '' ? undefined : Number(e.currentTarget.value) })} /></label>
          </div>
        {:else if spec.kind === 'text'}<label class="row"><input type="checkbox" data-testid="u2-field-multiline" checked={spec.multiline} onchange={e => setSpec({ ...spec, multiline: e.currentTarget.checked })} />{W.multiline}</label>
        {:else if spec.kind === 'choice'}
          <fieldset><legend>{W.choices}</legend>
            {#if fieldBreaks.some(use => use.control === 'choices')}<p class="link-warning" data-testid="u2-link-inline-choices">{inlineBreak(fieldBreaks.filter(use => use.control === 'choices'))}</p>{/if}
            {#each spec.choices as c, i (i)}<div class="choice"><label>{W.value}<input data-testid={`u2-choice-value-${i}`} value={c.value} oninput={e => setSpec({ ...spec, choices: spec.choices.map((v, n) => n === i ? { ...v, value: e.currentTarget.value } : v) })} /></label><label>{W.label}<input data-testid={`u2-choice-label-${i}`} value={c.label} oninput={e => setSpec({ ...spec, choices: spec.choices.map((v, n) => n === i ? { ...v, label: e.currentTarget.value } : v) })} /></label><button data-testid={`u2-choice-remove-${i}`} onclick={() => setSpec({ ...spec, choices: spec.choices.filter((_v, n) => n !== i) })}>{W.remove}</button></div>{/each}
            <button data-testid="u2-choice-add" onclick={() => setSpec({ ...spec, choices: [...spec.choices, { value: `option${spec.choices.length + 1}`, label: `${spec.choices.length + 1}` }] })}>{W.add}</button>
          </fieldset>
        {/if}
        {@render fieldBinding()}
      </details>
      <div class="row"><button data-testid="u2-field-apply" onclick={applyField}>{W.apply}</button><button data-testid="u2-field-cancel" onclick={() => { edit = structuredClone($state.snapshot(selected!)); error = ''; }}>{W.cancel}</button><button data-testid="u2-field-remove" onclick={() => selected && attempt(() => removeField(draft.document, selected.id))}>{W.remove}</button></div>
    </div>
  {/if}
  {#if draft.document.actions.length}<footer data-testid="u2-field-actions"><h3>{W.tryAction}</h3>{#each draft.document.actions as a (a.id)}<button data-testid={`u2-field-action-${a.id}`} disabled={!previewIdentity(draft, preview)} onclick={() => { const identity = previewIdentity(draft, preview); if (!identity) return; if (a.kind === 'jumpToSegment') onPreviewCommand({ ...identity, kind: 'play', segmentId: a.segmentId }); else onPreviewData({ ...data, [a.fieldId]: a.value }); }}>{a.name}</button>{/each}</footer>{/if}
  {#if error}<p role="alert" data-testid="u2-fields-error">{error}</p>{/if}
</section>
{#snippet fieldBinding()}
  <details data-testid="u2-bindings"><summary>🔗 {W.bindField}</summary>
    <label>{W.element}<select data-testid="u2-binding-element" value={element?.id ?? ''} onchange={e => bindElement = e.currentTarget.value}>{#each draft.document.elements as e (e.id)}<option value={e.id}>{e.name}</option>{/each}</select></label>
    <label>{W.property}<select data-testid="u2-binding-property" value={property} onchange={e => bindProperty = e.currentTarget.value as Property}>{#each properties as p (p)}<option value={p}>{propertyLabel(p)}</option>{/each}</select></label>
    <label>{W.fields}<select data-testid="u2-binding-field" bind:value={bindId}><option value="">{W.none}</option>{#each draft.document.fields.filter(f => bindingFields.includes(f.id)) as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
    {#if draft.document.fields.find(f => f.id === bindId)?.kind === 'list'}<label>{W.itemIndex}<input data-testid="u2-binding-index" bind:value={bindIndex} /></label>{/if}
    <button data-testid="u2-binding-apply" disabled={!element || !property} onclick={() => element && property && attempt(() => bindField(draft.document, element.id, property, bindId || undefined, draft.document.fields.find(f => f.id === bindId)?.kind === 'list' ? Number(bindIndex) : undefined))}>{W.apply}</button>
  </details>
{/snippet}
<style>
  .panel { min-width: 0; min-height:100%; padding:var(--space-3); background: var(--surface-1); }
  h2 { position:sticky;top:0;background:var(--surface-1);z-index:2;margin: 0 0 var(--space-3); font-size: var(--size-label); text-transform: uppercase; letter-spacing: var(--tracking-label); color: var(--text-3); }
  .fields { list-style: none; margin: 0 0 var(--space-2); padding: 0; max-height:160px;overflow:auto; }
  .fields button { width: 100%; display: flex; justify-content: space-between; height: auto; min-height: var(--control-height); text-align: left; }
  .fields span { color: var(--text-2); }
  .chosen { outline: 2px solid var(--focus); outline-offset: -2px; }
  .row { display: flex; gap: var(--space-2); align-items: center; flex-wrap: wrap; }
  label.row {flex-direction:row;} .row select {width:auto;flex:1;min-width:0;} h3 {font-size:var(--size-small);font-weight:600;margin:0;color:var(--text-2);}
  .advanced-meta {display:flex;justify-content:space-between;align-items:center;gap:8px;}
  .editor, details, footer { display: flex; flex-direction: column; gap: var(--space-2); margin-top: var(--space-3); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); min-width: 0; }
  input, select { min-width: 0; max-width: 100%; width: 100%; }
  input[type='checkbox'] {width:16px;height:16px;min-height:16px;flex:none;}
  .choice { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-1); }
  fieldset { min-width: 0; border: 1px solid var(--border); padding: var(--space-2); }
  summary { cursor: pointer; color: var(--text-2); }
  .file { margin-top: var(--space-3); }
  .link-warning { color: var(--warn); font-size: var(--size-small); }
  [role='alert'] { color: var(--error); font-size: var(--size-small); }
</style>
