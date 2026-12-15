<script lang="ts">
  import type { Document, Element, FontRecord, Property, ScalarValue, Binding } from '../../shared/designed';
  import { propertyKinds } from '../../shared/designed';
  import type { DocumentChange } from '../../shared/editor-ui';
  import { bindProperty, changeClockValueUnit, changeProperty, compatible, DOMAINS, propertyBinding, propertyValue } from './model/draft';
  import { editorFlag } from './canvas/geometry';
  import { editWords as W, wordingNeeded as N, propertyLabels, choiceLabel } from '../wording/edit-canvas';
  import FilePicker from './FilePicker.svelte';
  import {panels as P} from '../wording/edit-panels';
  interface Props { document: Document; elementId?: string; fonts?: FontRecord[]; onDocumentChange(next: Document, change: DocumentChange): void; onError(error: string): void; onImageFile?(file: File, elementId: string): void; onImportFont?(elementId: string): void }
  let { document: doc, elementId, fonts = [], onDocumentChange, onError, onImageFile, onImportFont }: Props = $props();
  const e = $derived(doc.elements.find(e => e.id === elementId));
  const locked = $derived(!e || editorFlag(doc, e.id, 'locked'));
  const advanced = new Set<Property>(['rotation','blend','anchorX','anchorY','overflow','mask']);
  const propertyList = $derived(e ? Object.keys(propertyKinds(e)) as Property[] : []);
  const geometry=new Set<Property>(['x','y','width','height','opacity']);
  const ownOrder:Property[]=['text','direction','display','valueMs','running','assetHash','fit','fillColour','borderColour','borderWidth','radius','fontSize','fontWeight','tracking','align','shrinkToFit','colour'];
  const own=$derived(propertyList.filter(p=>!advanced.has(p)&&!geometry.has(p)).sort((a,b)=>ownOrder.indexOf(a)-ownOrder.indexOf(b)));
  let error = $state(''), bindingOpen = $state<Property | undefined>();
  function commit(next: Document) { onDocumentChange(next, { transactionId: crypto.randomUUID() }); error = ''; }
  function attempt(fn: () => Document) { if(locked)return; try { commit(fn()); } catch { error = N.invalidValue; onError(error); } }
  function set(p: Property, value: ScalarValue) { if (e) attempt(() => changeProperty(doc, e!.id, p, value)); }
  function choices(p: Property) {
    if (!e) return [];
    return doc.fields.filter(f => compatible(e!, p, f)).flatMap(f => f.kind === 'list' ? f.default.map((_, index) => ({ key: `${f.id}:${index}`, label: `${f.label} · ${index+1}`, binding: { fieldId: f.id, index } as Binding })) : [{ key: f.id, label: f.label, binding: { fieldId: f.id } as Binding }]);
  }
  function bound(p: Property) { return e ? propertyBinding(e, p) : undefined; }
  function bind(p: Property, key: string) { if (e) attempt(() => bindProperty(doc, e!.id, p, choices(p).find(o => o.key === key)?.binding)); }
  function gradient(kind: 'solid' | 'linear') {
    if (e?.kind !== 'rectangle') return;
    attempt(() => {
      if (kind === 'linear' && (e!.bindings.fillColour || [...doc.segments, ...doc.updateTransitions].some(s => s.tracks.some(t => t.elementId === e!.id && t.property === 'fillColour')))) throw new Error('Remove fill track/binding first');
      const next = structuredClone(doc), rect = next.elements.find(n => n.id === e!.id)! as Extract<Element, { kind: 'rectangle' }>;
      const old = rect.properties.fill;
      rect.properties.fill = kind === 'linear' ? { kind, angle: 90, stops: [{ offset: 0, colour: old.kind === 'solid' ? old.colour : old.stops[0].colour }, { offset: 1, colour: '#000000' }] } : { kind, colour: old.kind === 'linear' ? old.stops[0].colour : old.colour }; return next;
    });
  }
  function editGradient(edit: (fill: Extract<Extract<Element, {kind:'rectangle'}>['properties']['fill'], { kind: 'linear' }>) => void) {
    if (locked) return;
    attempt(() => { const next = structuredClone(doc), rect = next.elements.find(n => n.id === e?.id); if (rect?.kind !== 'rectangle' || rect.properties.fill.kind !== 'linear') throw new Error();
      const fill = rect.properties.fill; edit(fill);
      if (!Number.isFinite(fill.angle) || fill.stops.length < 2 || fill.stops.some((s, i) => !Number.isFinite(s.offset) || s.offset < 0 || s.offset > 1 || !/^#[0-9a-f]{6}$/.test(s.colour) || (i > 0 && s.offset < fill.stops[i-1].offset))) throw new Error(); return next; });
  }
  function font(hash: string) {
    const f = [...doc.fonts,...fonts].find(f => f.hash === hash); if (!f || !e || locked) return;
    const next = structuredClone(doc), el = next.elements.find(n => n.id === e!.id)!;
    if ('style' in el.properties) el.properties.style.font = { hash: f.hash, family: f.family };
    if (!next.fonts.some(n => n.hash === hash)) next.fonts.push(f); commit(next);
  }
</script>
<section class="properties" data-testid="properties">
  <h2>{W.PROPERTIES}</h2>
  {#if e}
    <p class="element-name">{P.elementKinds[e.kind]} · {e.name}</p>
    {#if error}<p role="alert">{error}</p>{/if}
    <fieldset disabled={locked}>
      {#if e.kind === 'rectangle'}
        <label>{propertyLabels.fillColour}<select data-testid="fill-kind" value={e.properties.fill.kind} onchange={ev => gradient(ev.currentTarget.value as 'solid' | 'linear')}><option value="solid">{N.solid}</option><option value="linear">{N.gradient}</option></select></label>
        {#if e.properties.fill.kind === 'linear'}
          <label>{N.angle}<input data-testid="gradient-angle" type="number" value={e.properties.fill.angle} onchange={ev => editGradient(f => { f.angle = ev.currentTarget.valueAsNumber; })} /></label>
          {#each e.properties.fill.stops as stop, i}
            <div class="stop"><label>{N.offset}<input data-testid="gradient-offset-{i}" type="number" step="0.1" min="0" max="100" value={stop.offset*100} onchange={ev => editGradient(f => { f.stops[i].offset = ev.currentTarget.valueAsNumber/100; })} /></label><input aria-label={propertyLabels.colour} data-testid="gradient-colour-{i}" type="color" value={stop.colour} onchange={ev => editGradient(f => { f.stops[i].colour = ev.currentTarget.value; })} /><button data-testid="gradient-remove-{i}" disabled={e.properties.fill.stops.length <= 2} onclick={() => editGradient(f => { f.stops.splice(i,1); })}>{N.remove}</button></div>
          {/each}
          <button data-testid="gradient-add" onclick={() => editGradient(f => { f.stops.push({ offset: 1, colour: '#000000' }); })}>{N.addStop}</button>
        {/if}
      {/if}
      {#if e.kind==='text'}{@render property('text')}{/if}
      {#if e.kind === 'clock'}
        <label>{N.source}<select data-testid="clock-source" value={e.properties.source} onchange={ev => { const source = ev.currentTarget.value as 'internal' | 'data'; attempt(() => { const next = structuredClone(doc), clock = next.elements.find(n => n.id === e!.id); if (clock?.kind === 'clock') clock.properties.source = source; return next; }); }}><option value="internal">{N.internal}</option><option value="data">{N.data}</option></select></label>
        {#if e.properties.valueField}<label>{N.valueIn}<select data-testid="clock-value-unit" value={e.properties.valueUnit ?? 'ms'} onchange={ev => attempt(() => changeClockValueUnit(doc,e!.id,ev.currentTarget.value))}><option value="ms">{N.milliseconds}</option><option value="s">{N.seconds}</option></select></label>{/if}
        {#each own.filter(p=>['direction','display','valueMs','running'].includes(p)) as p}{@render property(p)}{/each}
      {/if}
      {#if e.kind==='image'}{@render property('assetHash')}{#if onImageFile}{#key e.id}<FilePicker testId="image-file" label={W.CHOOSE} accept="image/png,image/jpeg,image/webp" onFiles={files=>{if(e&&!locked)onImageFile?.(files[0],e.id);}} />{/key}{/if}{/if}
      {#if 'style' in e.properties}<div class="font-choice"><label>Font<select data-testid="property-font" value={e.properties.style.font.hash} onchange={ev => font(ev.currentTarget.value)}>{#each [...doc.fonts, ...fonts.filter(f => !doc.fonts.some(n => n.hash === f.hash))] as f (f.hash)}<option value={f.hash}>{f.family} · {f.weight}</option>{/each}</select></label>{#if onImportFont}<button data-testid="property-import-font" onclick={()=>{if(e&&!locked)onImportFont?.(e.id);}}>{N.importFont}</button>{/if}</div>
        <div class="pair">{@render property('fontSize')}{@render property('fontWeight')}</div>
      {/if}
      {#if e.kind==='rectangle'}{#if propertyList.includes('fillColour')}{@render property('fillColour')}{/if}<div class="pair">{@render property('borderColour')}{@render property('borderWidth')}</div>{/if}
      {#each own.filter(p=>!['fontSize','fontWeight'].includes(p)&&!(e.kind==='text'&&p==='text')&&!(e.kind==='image'&&p==='assetHash')&&!(e.kind==='rectangle'&&['fillColour','borderColour','borderWidth'].includes(p))&&!(e.kind==='clock'&&['direction','display','valueMs','running'].includes(p))) as p}{@render property(p)}{/each}
      <div class="pair">{@render property('x')}{@render property('y')}</div><div class="pair">{@render property('width')}{@render property('height')}</div>{@render property('opacity')}
      {#key e.id}<details data-testid="properties-advanced"><summary>{W.ADVANCED}</summary><div class="pair">{#each propertyList.filter(p=>p==='rotation'||p==='blend') as p}{@render property(p)}{/each}</div><div class="pair">{#each propertyList.filter(p=>p==='anchorX'||p==='anchorY') as p}{@render property(p)}{/each}</div>{#each propertyList.filter(p=>advanced.has(p)&&!['rotation','blend','anchorX','anchorY'].includes(p)) as p}{@render property(p)}{/each}</details>{/key}
    </fieldset>
  {:else}<p>{N.selectElement}</p>{/if}
</section>
{#snippet property(p: Property)}
  {#if e}
    {@const kind = propertyKinds(e)[p]}
    {@const value = propertyValue(e, p)}
    {@const binding = bound(p)}
    <div class="property-row">
      <label class:check={kind==='boolean'} for="prop-{e.id}-{p}" title={p === 'anchorX' ? '0 = left edge, 0.5 = centre, 1 = right edge. The element rotates and scales around this point.' : p === 'anchorY' ? '0 = top edge, 0.5 = centre, 1 = bottom edge. The element rotates and scales around this point.' : undefined}>{#if kind==='boolean'}<input id="prop-{e.id}-{p}" data-testid="property-{p}" type="checkbox" checked={value === true} onchange={ev => set(p, ev.currentTarget.checked)} />{/if}{propertyLabels[p]}</label><button class="bind" data-testid="bind-{p}" title={N.binding} aria-label="{N.binding} {propertyLabels[p]}" aria-expanded={bindingOpen === p} onclick={() => bindingOpen = bindingOpen === p ? undefined : p}>🔗</button>
      {#if kind === 'number'}<input id="prop-{e.id}-{p}" data-testid="property-{p}" type="number" step={p === 'opacity' || p === 'anchorX' || p === 'anchorY' ? '0.01' : 'any'} value={value as number} onchange={ev => set(p, ev.currentTarget.valueAsNumber)} />
      {:else if kind && kind in DOMAINS}<select id="prop-{e.id}-{p}" data-testid="property-{p}" value={String(value)} onchange={ev => set(p, ev.currentTarget.value)}>{#each DOMAINS[kind as keyof typeof DOMAINS] as option}<option value={option}>{choiceLabel(option)}</option>{/each}</select>
      {:else if kind === 'image'}<select id="prop-{e.id}-{p}" data-testid="property-{p}" value={String(value)} onchange={ev => set(p, ev.currentTarget.value)}>{#each Object.keys(doc.assets) as hash, i}<option value={hash}>Image {i+1}</option>{/each}</select>
      {:else if kind!=='boolean'}<input id="prop-{e.id}-{p}" data-testid="property-{p}" type={kind === 'colour' ? 'color' : 'text'} value={String(value ?? '')} onchange={ev => set(p, ev.currentTarget.value)} />{/if}
      {#if binding}<span class="bound" data-testid="bound-{p}">← {doc.fields.find(f => f.id === binding.fieldId)?.label ?? ''}{binding.index !== undefined ? ` · ${binding.index+1}` : ''}</span>{/if}
      {#if bindingOpen === p}<select class="binding" data-testid="binding-{p}" aria-label={N.binding} value={binding ? `${binding.fieldId}${binding.index !== undefined ? `:${binding.index}` : ''}` : ''} onchange={ev => bind(p, ev.currentTarget.value)}><option value="">{N.unbind}</option>{#each choices(p) as option}<option value={option.key}>{option.label}</option>{/each}</select>{/if}
    </div>
  {/if}
{/snippet}
<style>
  .properties { padding:12px; } h2 { font-size: var(--size-label); letter-spacing: var(--tracking-label); margin: 0 0 8px; } .element-name {color:var(--text);margin:0 0 8px;}
  .pair {display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:8px;} .font-choice {display:flex;gap:4px;align-items:end;flex-wrap:wrap;} .font-choice label {flex:1;min-width:100px;} .font-choice button {font-size:var(--size-small);padding:0 6px;} .check {display:flex;align-items:center;gap:6px;} .check input {width:16px;height:16px;min-height:16px;flex:none;}
  fieldset { padding: 0; border: 0; min-width: 0; } label { display: block; color: var(--text-2); font-size: var(--size-small); margin: 8px 0 4px; } input:not([type='checkbox']), select { width: 100%; min-width: 0; }
  .property-row { display: grid; grid-template-columns: 1fr 32px; align-items: center; gap: 4px; margin: 8px 0; } .property-row label { margin: 0; } .property-row > input:not([type='checkbox']), .property-row > select, .bound { grid-column: 1 / -1; }
  .bind { padding: 0; } .bound { color: var(--text-2); font-size: var(--size-small); } details { border-top: 1px solid var(--border); margin-top: 12px; padding-top: 12px; } summary { cursor: pointer; color: var(--text-2); }
  .stop { display: flex; gap: 4px; align-items: end; } .stop label { min-width: 0; flex: 1; } .stop input[type='color'] { width: 32px; } .stop button { max-width: 70px; overflow: hidden; } [role='alert'] { color: var(--error); }
</style>
