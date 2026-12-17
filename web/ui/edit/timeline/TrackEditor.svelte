<script lang="ts">
  import { onDestroy, tick, type Snippet } from 'svelte';
  import type { GuardProps } from '../panels/interfaces';
  import { propertyLabels } from '../../wording/edit-canvas';
  import { propertyKinds, type Document, type Easing, type Keyframe, type Property, type ScalarSpec, type Track } from '../../../shared/designed';
  import { panels as W } from '../../wording/edit-panels';
  import ScalarInput from '../fields/ScalarInput.svelte';
  import { enumValues, finite, propertyValid } from '../fields/model';
  import { putKeyframe, trackValue } from './model';
  import {timePercent} from './geometry';
  let { document: design, tracks, durationMs, timeMs = 0, prefix = 'u2', ruler, onChange, registerSaveGuard, onPendingChange }: GuardProps & {
    document: Document; tracks: Track[]; durationMs: number; timeMs?: number; prefix?: string; ruler?:Snippet; onChange(tracks: Track[]): void;
  } = $props();
  let elementId = $state(''), property = $state<Property>('x'), selected = $state(0), keyIndex = $state(0), error = $state('');
  let time = $state('0'), value = $state<unknown>(0), easing = $state<Easing['kind']>('linear'), curve = $state(['0.25', '0.1', '0.25', '1']);
  let trackPickerOpen=$state(false);
  const element = $derived(design.elements.find(e => e.id === elementId) ?? design.elements[0]);
  const properties = $derived(element ? Object.keys(propertyKinds(element)) as Property[] : []);
  const chosenProperty = $derived(properties.includes(property) ? property : properties[0]);
  const track = $derived(tracks[selected]);
  const trackElement = $derived(track && design.elements.find(e => e.id === track.elementId));
  const kind = $derived(trackElement && track && propertyKinds(trackElement)[track.property]);
  const spec = $derived(kind === 'text' ? { kind: 'text' as const, multiline: true } : { kind: kind ?? 'number' } as ScalarSpec | { kind: keyof typeof enumValues });
  const key = $derived(track?.keyframes[keyIndex]);
  let sourceBasis = '', baseline = $state('');
  const pending = $derived(!!track && JSON.stringify([time, value, easing, curve]) !== baseline);
  $effect(() => {
    const nextBasis = JSON.stringify([design.id, track?.elementId, track?.property, keyIndex, key]);
    if (sourceBasis === nextBasis) return;
    sourceBasis = nextBasis;
    const nextTime = String(key?.timeMs ?? 0), nextValue = key?.value ?? (track && trackElement ? trackValue(trackElement, track.property) : 0);
    const nextEasing = key?.easing.kind ?? (kind === 'number' || kind === 'colour' ? 'linear' : 'snap');
    const nextCurve = key?.easing.kind === 'cubic-bezier' ? key.easing.controlPoints.map(String) : ['0.25', '0.1', '0.25', '1'];
    time = nextTime; value = nextValue; easing = nextEasing; curve = nextCurve;
    baseline = JSON.stringify([nextTime, nextValue, nextEasing, nextCurve]); error = '';
  });
  $effect(() => { onPendingChange?.(pending); });
  $effect(() => registerSaveGuard?.(async () => { if (pending && !applyKey()) return false; await tick(); return true; }));
  onDestroy(() => onPendingChange?.(false));
  function propertyLabel(p: Property) { return p === 'width' ? 'Width' : p === 'height' ? 'Height' : propertyLabels[p] ?? p; }
  function trackCaption(elementName: string, p: Property) { return `${elementName} · ${propertyLabel(p)}`; }
  function addTrack() {
    if (!element || !chosenProperty || tracks.some(t => t.elementId === element.id && t.property === chosenProperty)) return;
    const k = propertyKinds(element)[chosenProperty];
    const t = { elementId: element.id, property: chosenProperty, keyframes: [{ timeMs: 0, value: trackValue(element, chosenProperty), easing: { kind: k === 'number' || k === 'colour' ? 'linear' : 'snap' } }] } as Track;
    selected = tracks.length; keyIndex = 0; onChange([...tracks, t]);
  }
  function applyKey(add = false, at = timeMs): boolean {
    if (!track || !trackElement) return false;
    try {
      const timing: Easing = easing === 'cubic-bezier' ? { kind: easing, controlPoints: curve.map(finite) as [number, number, number, number] } : { kind: easing };
      const newKey = { timeMs: add ? at : finite(time), value: add ? trackValue(trackElement, track.property) : value, easing: timing } as Keyframe;
      if (!propertyValid(trackElement, track.property, newKey.value, design)) throw new Error();
      const updated = putKeyframe(design, $state.snapshot(track), durationMs, newKey, add ? undefined : key?.timeMs);
      keyIndex = updated.keyframes.findIndex(k => k.timeMs === newKey.timeMs);
      onChange(tracks.map((t, i) => i === selected ? updated : t)); error = ''; return true;
    } catch { error = W.invalid; return false; }
  }
</script>
<div class="tracks" class:withRuler={!!ruler} data-testid={`${prefix}-tracks`}>
  <div class="track-lanes">
  {#if ruler}<div class="track-row" data-testid={`${prefix}-ruler`}><span>{W.timeline}</span><div class="lane ruler">{@render ruler()}</div></div>{/if}
  {#each tracks as t, i (`${t.elementId}-${t.property}`)}
    <div class="track-row">
      <button data-testid={`${prefix}-track-select-${i}`} class:chosen={selected === i} onclick={() => { selected = i; keyIndex = 0; }}>{trackCaption(design.elements.find(e => e.id === t.elementId)?.name ?? '', t.property)}</button>
      <div class="lane" role="group" aria-label={W.timeline}>
        {#each t.keyframes as k, n (k.timeMs)}<button class="key" style:left={`${timePercent(k.timeMs, durationMs)}%`} data-testid={`${prefix}-key-select-${i}-${n}`} aria-label={W.keyAccessible(k.timeMs)} onclick={() => { selected = i; keyIndex = n; }}>◆</button>{/each}
      </div>
    </div>
  {/each}
  </div>
  <div class="track-tools">
  {#if ruler}<div class="track-add-controls" class:expanded={trackPickerOpen}>
    <button class="track-toggle" data-testid={`${prefix}-track-toggle`} aria-expanded={trackPickerOpen} aria-controls={`${prefix}-track-form`} onclick={()=>trackPickerOpen=!trackPickerOpen}>{W.addTrack}</button>
    {@render trackForm()}
  </div>{/if}
  {#if track && trackElement}
    <div class="row">
      <button data-testid={`${prefix}-key-add`} onclick={() => applyKey(true)}>{W.addKey}</button>
      <button data-testid={`${prefix}-track-remove`} onclick={() => { const removed = selected; selected = 0; keyIndex = 0; onChange(tracks.filter((_t, i) => i !== removed)); }}>{W.removeTrack}</button>
      <ScalarInput {spec} {value} document={design} label={W.value} testId={`${prefix}-key-value`} onChange={v => value = v} />
      <label>{W.time}<input data-testid={`${prefix}-key-time`} bind:value={time} /></label>
      <label>{W.easing}<select data-testid={`${prefix}-key-easing`} bind:value={easing}>
        {#each Object.entries(W.presets).filter(([k]) => kind === 'number' || kind === 'colour' || k === 'snap') as [value, label] (value)}<option {value}>{label}</option>{/each}
        {#if kind === 'number' || kind === 'colour'}<option value="cubic-bezier">{W.curve}</option>{/if}
      </select></label>
      <button data-testid={`${prefix}-key-apply`} onclick={() => applyKey()}>{W.apply}</button>
      <button data-testid={`${prefix}-key-remove`} disabled={!key} onclick={() => { onChange(tracks.map((t, i) => i === selected ? { ...t, keyframes: t.keyframes.filter((_k, n) => n !== keyIndex) } as Track : t)); keyIndex = 0; }}>{W.removeKey}</button>
    </div>
    <details data-testid={`${prefix}-key-advanced`}><summary>{W.advanced}</summary>
      {#if easing === 'cubic-bezier'}<fieldset><legend>{W.curve}</legend>{#each curve as coordinate, i (i)}<label>{W.curveCoordinates[i]}<input data-testid={`${prefix}-key-curve-${i}`} value={coordinate} oninput={e => curve[i] = e.currentTarget.value} /></label>{/each}</fieldset>{/if}
    </details>
  {/if}
  {#if !ruler}{@render trackForm()}{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  </div>
</div>
{#snippet trackForm()}
  <div class="row track-form" id={`${prefix}-track-form`} data-testid={`${prefix}-track-form`}>
    <label>{W.element}<select data-testid={`${prefix}-track-element`} value={element?.id} onchange={e => elementId = e.currentTarget.value}>{#each design.elements as e (e.id)}<option value={e.id}>{e.name}</option>{/each}</select></label>
    <label>{W.property}<select data-testid={`${prefix}-track-property`} value={chosenProperty} onchange={e => property = e.currentTarget.value as Property}>{#each properties as p (p)}<option value={p}>{propertyLabel(p)}</option>{/each}</select></label>
    <button data-testid={`${prefix}-track-add`} disabled={!element} onclick={addTrack}>{W.addTrack}</button>
  </div>
{/snippet}
<style>
  .tracks { min-width: 0; display: flex; flex-direction: column; gap: var(--space-2); }
  .track-lanes,.track-tools {min-width:0;display:flex;flex-direction:column;gap:4px;flex-shrink:0;} .lane.ruler {height:28px;} .track-row > span {color:var(--text-2);font-size:var(--size-small);} @media(min-width:1800px){.tracks.withRuler {display:grid;grid-template-columns:minmax(0,1fr) 520px;gap:16px;}}
  .track-add-controls {display:grid;grid-template-columns:200px minmax(0,1fr);gap:var(--space-2);align-items:end;} .track-toggle {grid-column:1;grid-row:1;} .track-add-controls .track-form {display:none;grid-column:2;grid-row:1;} .track-add-controls.expanded .track-form {display:flex;}
  @media(min-width:1800px){.tracks.withRuler .track-add-controls {display:block;} .tracks.withRuler .track-add-controls .track-form {display:flex;} .tracks.withRuler .track-toggle {display:none;}}
  .row { display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: end; }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); }
  input, select { max-width: 180px; min-width: 0; }
  .track-row { display: grid; grid-template-columns: 200px minmax(100px, 1fr); gap: var(--space-2); align-items: center; }
  .lane { position: relative; height: 32px; background: var(--surface-2); border-bottom: 1px solid var(--border-strong); margin-right: 16px; }
  .key { position: absolute; padding: 0; border: none; background: transparent; transform: translateX(-50%); color: var(--focus); }
  .chosen { outline: 2px solid var(--focus); outline-offset: -2px; }
  fieldset { border: 1px solid var(--border); display: flex; gap: var(--space-2); flex-wrap: wrap; }
  summary { cursor: pointer; color: var(--text-2); } [role='alert'] { color: var(--error); }
</style>
