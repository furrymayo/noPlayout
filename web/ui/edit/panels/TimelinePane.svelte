<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import type { TimelineProps } from './interfaces';
  import type { RegisterSaveGuard } from '../fields/links';
  import type { Document, Track } from '../../../shared/designed';

  import { panels as W } from '../../wording/edit-panels';
  import { finite, freshId } from '../fields/model';
  import { addStep, removeSegment, setDuration, setUpdate } from '../timeline/model';
  import { previewIdentity } from '../timeline/preview';
  import TrackEditor from '../timeline/TrackEditor.svelte';
  import ActionsEditor from '../timeline/ActionsEditor.svelte';
  import {timePercent} from '../timeline/geometry';
  let { draft, selection, preview, onDocumentChange, onSelectionChange, onPreviewCommand, registerSaveGuard, onPendingChange, scrubPoint, onScrubPoint }: TimelineProps = $props();
  const segment = $derived(draft.document.segments.find(s => s.id === selection.segmentId) ?? draft.document.segments[0]);
  const identity = $derived(previewIdentity(draft, preview));
  let error = $state(''), duration = $state('0'), scrub = $state(0);
  let updateField = $state(''), updateSegment = $state(''), updateDuration = $state('300'), updateTracks = $state<Track[]>([]);
  let editingUpdate = $state<{ fieldId: string; segmentId: string }>();
  let updateActive = $state(false), updateBaseline = $state('');
  let parts = $state({ track: false, updateTrack: false, actions: false });
  const children: Partial<Record<keyof typeof parts, () => Promise<boolean>>> = {};
  function collect(key: keyof typeof parts): RegisterSaveGuard { return guard => { children[key] = guard; return () => { if (children[key] === guard) delete children[key]; }; }; }
  const trackRegister = collect('track'), updateRegister = collect('updateTrack'), actionRegister = collect('actions');
  const durationPending = $derived(duration !== String(segment.durationMs));
  const updateSignature = $derived(JSON.stringify([updateField || draft.document.fields[0]?.id || '', updateSegment || segment.id, updateDuration, updateTracks]));
  const updatePending = $derived(updateActive && updateSignature !== updateBaseline);
  const pending = $derived(durationPending || updatePending || parts.track || parts.updateTrack || parts.actions);
  const durationIdentity = $derived(JSON.stringify([draft.document.id, segment.id, segment.durationMs]));
  const documentId = $derived(draft.document.id);
  let durationBasis = '', disposed = false;
  $effect(() => { const basis = durationIdentity; if (durationBasis === basis) return; durationBasis = basis; duration = String(segment.durationMs); error = ''; });
  $effect(() => { onPendingChange?.(pending); });
  $effect(() => registerSaveGuard?.(async () => {
    const id = draft.document.id, revision = draft.documentRevision;
    const current = () => !disposed && draft.document.id === id && draft.documentRevision === revision;
    if (durationPending && !attempt(() => setDuration(draft.document, segment.id, finite(duration)))) return false;
    await tick();
    if (!current()) return false;
    if (children.track && !await children.track()) return false;
    if (children.updateTrack && !await children.updateTrack()) return false;
    if (!current()) return false;
    if (updatePending && !applyUpdate()) return false;
    await tick();
    if (!current()) return false;
    if (children.actions && !await children.actions()) return false;
    return current();
  }));
  onDestroy(() => { disposed = true; onPendingChange?.(false); });
  $effect(() => {
    const point = scrubPoint;
    const current = point && point.segmentId === segment.id && Number.isFinite(point.timeMs) && point.timeMs >= 0 && point.timeMs <= segment.durationMs
      && (!('documentId' in point) || point.documentId === draft.document.id)
      && (!('documentRevision' in point) || point.documentRevision === draft.documentRevision)
      && (!('editSequence' in point) || point.editSequence === draft.editSequence);
    if (current) scrub = point.timeMs;
    else if (preview?.state === 'running' && preview.segmentId === segment.id && identity) scrub = preview.timeMs;
    else scrub = 0;
  });
  $effect(() => { const _document = documentId; updateField = ''; updateSegment = ''; updateDuration = '300'; updateTracks = []; editingUpdate = undefined; updateActive = false; updateBaseline = ''; });
  function commit(next: Document) { onDocumentChange(next, { transactionId: freshId('timeline') }); error = ''; }
  function attempt(work: () => Document): boolean { try { commit(work()); return true; } catch { error = W.invalid; return false; } }
  function applyUpdate(): boolean {
    const fieldId = updateField || draft.document.fields[0]?.id || '', segmentId = updateSegment || segment.id;
    if (!attempt(() => setUpdate(draft.document, { fieldId, segmentId, durationMs: finite(updateDuration), tracks: $state.snapshot(updateTracks) }, editingUpdate))) return false;
    editingUpdate = { fieldId, segmentId }; updateBaseline = updateSignature; updateActive = false; return true;
  }
  function cursor(segmentId: string, timeMs: number) { onScrubPoint?.({ documentId: draft.document.id, documentRevision: draft.documentRevision, editSequence: draft.editSequence, segmentId, timeMs }); }
  function seek(raw: string) {
    if (!identity && !onScrubPoint) return;
    const value = Number(raw); if (!Number.isFinite(value)) return;
    scrub = Math.min(segment.durationMs, Math.max(0, value)); cursor(segment.id, scrub);
    if (identity) onPreviewCommand({ ...identity, requestId: freshId('seek'), kind: 'seek', segmentId: segment.id, timeMs: scrub });
  }
  function choose(id: string) { onSelectionChange({ ...selection, segmentId: id }); scrub = 0; cursor(id, 0); }
</script>
<section class="timeline" aria-label={W.timeline} data-testid="u2-timeline">
  <div class="strip">
    {#each draft.document.segments as s, i (s.id)}
      <div class="segment" class:chosen={s.id === segment.id}>
        <button data-testid={`u2-segment-select-${s.id}`} onclick={() => choose(s.id)}>{s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}</button>
        <button data-testid={`u2-segment-play-${s.id}`} aria-label={`${W.play} ${s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}`} disabled={!identity} onclick={() => identity && onPreviewCommand({ ...identity, requestId: freshId('play'), kind: 'play', segmentId: s.id })}>▶</button>
      </div>
    {/each}
    <button data-testid="u2-step-add" onclick={() => attempt(() => addStep(draft.document))}>{W.addStep}</button>
    {#if segment.kind === 'step'}<button data-testid="u2-step-remove" onclick={() => attempt(() => removeSegment(draft.document, segment.id))}>{W.remove}</button>{/if}
    <button data-testid="u2-play" disabled={!identity} aria-label={W.play} onclick={() => identity && onPreviewCommand({ ...identity, requestId: freshId('play'), kind: 'play', segmentId: segment.id })}>▶</button>
    <button data-testid="u2-pause" disabled={!identity} aria-label={W.pause} onclick={() => identity && onPreviewCommand({ ...identity, requestId: freshId('pause'), kind: 'pause' })}>❚❚</button>
    <label class="row"><input data-testid="u2-loop" type="checkbox" disabled={!identity} checked={preview?.state === 'running' && preview.loop} onchange={e => identity && onPreviewCommand({ ...identity, requestId: freshId('loop'), kind: 'loop', enabled: e.currentTarget.checked })} />{W.loop}</label>
    <output class="num" data-testid="u2-time">{scrub.toFixed(0)} ms</output>
    <div class="duration"><label>{W.duration}<input data-testid="u2-duration" bind:value={duration} /></label><button data-testid="u2-duration-apply" onclick={() => attempt(() => setDuration(draft.document, segment.id, finite(duration)))}>{W.apply}</button></div>
  </div>
  {#snippet ruler()}<div class="ruler-scale">
    {#each [0,.25,.5,.75,1] as fraction}<span class="tick" style:left={`${timePercent(fraction*segment.durationMs,segment.durationMs)}%`}>{Math.round(fraction*segment.durationMs)}</span>{/each}
    <span class="playhead" data-testid="u2-playhead" style:left={`${timePercent(scrub, segment.durationMs)}%`} aria-hidden="true"></span>
    <input aria-label={W.timeline} data-testid="u2-scrub" type="range" min="0" max={segment.durationMs} step="1" value={scrub} disabled={!identity && !onScrubPoint} oninput={e => seek(e.currentTarget.value)} />
  </div>{/snippet}
  <TrackEditor {ruler} document={draft.document} tracks={segment.tracks} durationMs={segment.durationMs} timeMs={scrub} registerSaveGuard={trackRegister} onPendingChange={next => parts.track = next} onChange={tracks => commit({ ...draft.document, segments: draft.document.segments.map(s => s.id === segment.id ? { ...s, tracks } : s) })} />
  <details data-testid="u2-update"><summary>{W.updates}</summary>
    <div class="row">
      {#each draft.document.updateTransitions as u, i (`${u.fieldId}-${u.segmentId}`)}<button data-testid={`u2-update-select-${i}`} onclick={() => { editingUpdate = { fieldId: u.fieldId, segmentId: u.segmentId }; updateField = u.fieldId; updateSegment = u.segmentId; updateDuration = String(u.durationMs); updateTracks = structuredClone($state.snapshot(u.tracks)); updateBaseline = JSON.stringify([u.fieldId, u.segmentId, String(u.durationMs), u.tracks]); updateActive = false; }}>{draft.document.fields.find(f => f.id === u.fieldId)?.label} · transition {draft.document.segments.findIndex(s => s.id === u.segmentId) + 1}</button>{/each}
      <button data-testid="u2-update-add" onclick={() => { editingUpdate = undefined; updateField = ''; updateSegment = ''; updateDuration = '300'; updateTracks = []; updateBaseline = ''; updateActive = true; }}>{W.add}</button>
      <label>{W.fields}<select data-testid="u2-update-field" bind:value={updateField} onchange={() => updateActive = true}>{#each draft.document.fields as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
      <label>{W.timeline}<select data-testid="u2-update-segment" bind:value={updateSegment} onchange={() => updateActive = true}>{#each draft.document.segments as s, i (s.id)}<option value={s.id}>{s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}</option>{/each}</select></label>
      <label>{W.duration}<input data-testid="u2-update-duration" bind:value={updateDuration} oninput={() => updateActive = true} /></label>
      <button data-testid="u2-update-apply" onclick={applyUpdate}>{W.apply}</button>
      {#if editingUpdate}<button data-testid="u2-update-remove" onclick={() => { commit({ ...draft.document, updateTransitions: draft.document.updateTransitions.filter(u => !(u.fieldId === editingUpdate?.fieldId && u.segmentId === editingUpdate?.segmentId)) }); editingUpdate = undefined; }}>{W.remove}</button>{/if}
    </div>
    <TrackEditor document={draft.document} tracks={updateTracks} durationMs={Number(updateDuration)} prefix="u2-update" registerSaveGuard={updateRegister} onPendingChange={next => parts.updateTrack = next} onChange={tracks => { updateTracks = tracks; updateActive = true; }} />
  </details>
  <ActionsEditor document={draft.document} onChange={commit} registerSaveGuard={actionRegister} onPendingChange={next => parts.actions = next} />
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>
  .timeline { padding:var(--space-3); background: var(--surface-1); border-top: 1px solid var(--border); overflow: auto; min-width: 0; height: 100%; display: flex; flex-direction: column; gap:var(--space-2); }
  .strip, .row, .duration { display: flex; align-items: center; gap: var(--space-2); flex-wrap: wrap; }
  .segment { display: flex; border-radius: var(--radius-control); } .segment.chosen { outline: 2px solid var(--focus); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); }
  .strip {flex-shrink:0;gap:4px;} .strip button {padding:0 8px;font-size:var(--size-small);} .duration {margin-left:auto;align-items:center;flex-wrap:nowrap;} .duration label {flex-direction:row;align-items:center;} .duration input {width:72px;} label.row {flex-direction:row;gap:4px;} .row input[type='checkbox'] {width:16px;height:16px;min-height:16px;}
  .ruler-scale {position:relative;height:100%;width:100%;} .tick {position:absolute;bottom:2px;transform:translateX(-50%);font-size:11px;color:var(--text-3);pointer-events:none;} .tick:first-child {transform:none;} .tick:nth-child(5) {transform:translateX(-100%);} .playhead {position:absolute;top:0;bottom:0;width:2px;background:var(--focus);transform:translateX(-50%);pointer-events:none;} .ruler-scale input {position:absolute;inset:0;width:100%;height:100%;padding:0;margin:0;appearance:none;opacity:0;cursor:ew-resize;} .ruler-scale input::-webkit-slider-thumb {appearance:none;width:0;height:24px;} .ruler-scale input::-moz-range-thumb {width:0;border:0;} .ruler-scale:focus-within {outline:2px solid var(--focus);}
  input:not([type='range']), select { max-width: 180px; } summary { color: var(--text-2); cursor: pointer; }
  [role='alert'] { color: var(--error); }
</style>
