<script lang="ts">
  import type { Document, Track } from '../../../shared/designed';
  import type { TimelinePaneProps } from '../../../shared/editor-ui';
  import { panels as W } from '../../wording/edit-panels';
  import { finite, freshId } from '../fields/model';
  import { addStep, removeSegment, setDuration, setUpdate } from '../timeline/model';
  import { previewIdentity } from '../timeline/preview';
  import TrackEditor from '../timeline/TrackEditor.svelte';
  import ActionsEditor from '../timeline/ActionsEditor.svelte';
  let { draft, selection, preview, onDocumentChange, onSelectionChange, onPreviewCommand }: TimelinePaneProps = $props();
  const segment = $derived(draft.document.segments.find(s => s.id === selection.segmentId) ?? draft.document.segments[0]);
  const identity = $derived(previewIdentity(draft, preview));
  let error = $state(''), duration = $state('0'), scrub = $state(0);
  let updateField = $state(''), updateSegment = $state(''), updateDuration = $state('300'), updateTracks = $state<Track[]>([]);
  let editingUpdate = $state<{ fieldId: string; segmentId: string }>();
  $effect(() => { duration = String(segment.durationMs); const _id = draft.editSequence; error = ''; });
  $effect(() => { if (preview?.state === 'running' && preview.segmentId === segment.id && identity) scrub = preview.timeMs; else scrub = 0; });
  $effect(() => { const _document = draft.document.id; updateField = ''; updateSegment = ''; updateDuration = '300'; updateTracks = []; editingUpdate = undefined; });
  function commit(next: Document) { onDocumentChange(next, { transactionId: freshId('timeline') }); error = ''; }
  function attempt(work: () => Document) { try { commit(work()); } catch { error = W.invalid; } }
  function seek(raw: string) { if (!identity) return; const value = Number(raw); if (!Number.isFinite(value)) return; scrub = Math.min(segment.durationMs, Math.max(0, value)); onPreviewCommand({ ...identity, requestId: freshId('seek'), kind: 'seek', segmentId: segment.id, timeMs: scrub }); }
  function choose(id: string) { onSelectionChange({ ...selection, segmentId: id }); scrub = 0; }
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
  </div>
  <label class="scrub">{W.timeline}<input data-testid="u2-scrub" type="range" min="0" max={segment.durationMs} step="1" value={scrub} disabled={!identity} oninput={e => seek(e.currentTarget.value)} /></label>
  <div class="duration"><label>{W.duration}<input data-testid="u2-duration" bind:value={duration} /></label><button data-testid="u2-duration-apply" onclick={() => attempt(() => setDuration(draft.document, segment.id, finite(duration)))}>{W.apply}</button></div>
  <TrackEditor document={draft.document} tracks={segment.tracks} durationMs={segment.durationMs} timeMs={scrub} onChange={tracks => commit({ ...draft.document, segments: draft.document.segments.map(s => s.id === segment.id ? { ...s, tracks } : s) })} />
  <details data-testid="u2-update"><summary>{W.updates}</summary>
    <div class="row">
      {#each draft.document.updateTransitions as u, i (`${u.fieldId}-${u.segmentId}`)}<button data-testid={`u2-update-select-${i}`} onclick={() => { editingUpdate = { fieldId: u.fieldId, segmentId: u.segmentId }; updateField = u.fieldId; updateSegment = u.segmentId; updateDuration = String(u.durationMs); updateTracks = structuredClone($state.snapshot(u.tracks)); }}>{draft.document.fields.find(f => f.id === u.fieldId)?.label} · {draft.document.segments.findIndex(s => s.id === u.segmentId) + 1}</button>{/each}
      <button data-testid="u2-update-add" onclick={() => { editingUpdate = undefined; updateField = ''; updateSegment = ''; updateDuration = '300'; updateTracks = []; }}>{W.add}</button>
      <label>{W.fields}<select data-testid="u2-update-field" bind:value={updateField}>{#each draft.document.fields as f (f.id)}<option value={f.id}>{f.label}</option>{/each}</select></label>
      <label>{W.timeline}<select data-testid="u2-update-segment" bind:value={updateSegment}>{#each draft.document.segments as s, i (s.id)}<option value={s.id}>{s.kind === 'in' ? W.in : s.kind === 'out' ? W.out : W.step(i)}</option>{/each}</select></label>
      <label>{W.duration}<input data-testid="u2-update-duration" bind:value={updateDuration} /></label>
      <button data-testid="u2-update-apply" onclick={() => attempt(() => setUpdate(draft.document, { fieldId: updateField || draft.document.fields[0]?.id || '', segmentId: updateSegment || segment.id, durationMs: finite(updateDuration), tracks: $state.snapshot(updateTracks) }, editingUpdate))}>{W.apply}</button>
      {#if editingUpdate}<button data-testid="u2-update-remove" onclick={() => { commit({ ...draft.document, updateTransitions: draft.document.updateTransitions.filter(u => !(u.fieldId === editingUpdate?.fieldId && u.segmentId === editingUpdate?.segmentId)) }); editingUpdate = undefined; }}>{W.remove}</button>{/if}
    </div>
    <TrackEditor document={draft.document} tracks={updateTracks} durationMs={Number(updateDuration)} prefix="u2-update" onChange={tracks => updateTracks = tracks} />
  </details>
  <ActionsEditor document={draft.document} onChange={commit} />
  {#if error}<p role="alert">{error}</p>{/if}
</section>
<style>
  .timeline { padding: var(--space-4); background: var(--surface-1); border-top: 1px solid var(--border); overflow: auto; min-width: 0; height: 100%; display: flex; flex-direction: column; gap: var(--space-2); }
  .strip, .row, .duration { display: flex; align-items: center; gap: var(--space-2); flex-wrap: wrap; }
  .segment { display: flex; border-radius: var(--radius-control); } .segment.chosen { outline: 2px solid var(--focus); }
  label { display: flex; flex-direction: column; gap: var(--space-1); color: var(--text-2); font-size: var(--size-small); }
  .scrub input { width: 100%; padding: 0; } .duration { align-items: end; }
  .row input[type='checkbox'] { width: var(--control-height); }
  input:not([type='range']), select { max-width: 180px; } summary { color: var(--text-2); cursor: pointer; }
  [role='alert'] { color: var(--error); }
</style>
