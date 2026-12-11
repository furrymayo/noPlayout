<script lang="ts">
  // One On-air chip (UI.md §2.2 "On-air strip" Δ9, §2.9, §2.10 (a); rev 4 p.4/p.6/p.9):
  // "L1 · 10 Scorebug", the step readout, the On-air notes, then after a thin divider the
  // item's pinned actions ("Start clock", "Set clock…"), then [■] = OUT on that instance by
  // the layer selector (GAP-E2), so it never changes the selection. A pinned action with a
  // payload opens its form above the chip; one without fires at once.
  import { popup } from '../data/link/popup.ts';
  import { strip as W } from '../../wording/strip.ts';
  import ActionForm from './ActionForm.svelte';
  import type { ChipModel, PinnedAction } from './strip.ts';
  import NoteTag from './NoteTag.svelte';

  let {
    chip,
    onOut,
    onAction,
    onOpenHealth,
  }: {
    chip: ChipModel;
    onOut: (chip: ChipModel) => void;
    /** Sends a custom action to this instance's item; throws `ApiError` on refusal. */
    onAction: (chip: ChipModel, action: PinnedAction, payload: Record<string, unknown>) => Promise<void>;
    onOpenHealth: () => void;
  } = $props();

  let form = $state<PinnedAction | null>(null);
  const setClock = $derived(chip.pinned.find((p) => p.schema && /clock/i.test(`${p.id} ${p.name}`)) ?? null);

  function act(p: PinnedAction) {
    if (p.schema) {
      form = p;
    } else {
      // The owner already surfaced the refusal as a toast; only payload forms rethrow.
      void onAction(chip, p, {}).catch(() => {});
    }
  }
</script>

<span class="oc" data-testid="chip" data-layer={chip.entry.layer} data-instance={chip.entry.instanceId}>
  <span class="text">{chip.text}</span>
  {#if chip.step}<span class="meta num">{chip.step}</span>{/if}
  {#if chip.phase}<span class="meta">{chip.phase}</span>{/if}
  <NoteTag notes={chip.notes} tags={chip.tags} {setClock} onSetClock={(p) => (form = p)} {onOpenHealth} />
  {#if chip.pinned.length}
    <span class="divider"></span>
    {#each chip.pinned as p (p.id)}
      <button type="button" class="act" data-testid="pinned-{p.id}" onclick={() => act(p)}>{p.label}</button>
    {/each}
  {/if}
  <button type="button" class="x" title={W.CHIP_OUT(chip.entry.label)} aria-label={W.CHIP_OUT(chip.entry.label)} data-testid="chip-out" onclick={() => onOut(chip)}>■</button>
  {#if form}
    <span class="pop" data-popup-above use:popup={() => form = null}>
      <ActionForm
        actionName={form.name}
        label={chip.entry.label}
        schema={form.schema}
        send={(payload) => onAction(chip, form as PinnedAction, payload)}
        onClose={() => (form = null)}
      />
      <span class="arrow"></span>
    </span>
  {/if}
</span>

<style>
  .oc {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 4px 0 10px;
    border-radius: var(--radius-control);
    background: var(--tally-program-tint);
    border: 1px solid rgba(229, 51, 42, 0.55);
    font-size: 14px;
    font-weight: 600;
    white-space: nowrap;
  }
  .meta {
    font-size: 12.5px;
    font-weight: 500;
    color: var(--text-2);
  }
  .divider {
    width: 1px;
    height: 18px;
    background: rgba(255, 255, 255, 0.25);
  }
  .act {
    display: inline-flex;
    align-items: center;
    height: 24px;
    padding: 0 9px;
    border-radius: var(--radius-chip);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
  }
  .x {
    width: 24px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: 4px;
    background: rgba(255, 255, 255, 0.1);
    color: var(--text);
    font-size: 10px;
    display: inline-grid;
    place-items: center;
  }
  .x:hover {
    background: rgba(255, 255, 255, 0.2);
  }
  .pop {
    width:520px;
    position: absolute;
    left: 0;
    bottom: calc(100% + 12px);
    z-index: 40;
    white-space: normal;
    font-weight: 400;
  }
  .arrow {
    position: absolute;
    left: 40px;
    bottom: -8px;
    width: 16px;
    height: 16px;
    background: var(--surface-2);
    border-right: 1px solid var(--border-strong);
    border-bottom: 1px solid var(--border-strong);
    transform: rotate(45deg);
  }
</style>
