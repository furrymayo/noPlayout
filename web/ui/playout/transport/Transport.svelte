<script lang="ts">
  // The transport bar (UI.md §2.1–§2.3; tokens: bar 112, keys 72 high, TAKE 28/700 and ≥ 200
  // wide, Take ID zone at the left end behind a 2 × 80 divider, Target readout 16/600 takes the
  // remaining width, CLEAR LAYER / CLEAR ALL set apart at the right). Everything it says is
  // the `TransportModel`; every press is a callback. D-054: no key ever asks for confirmation.
  import { playout as W } from '../../wording/playout.ts';
  import { store } from '../../lib/store.svelte.ts';
  import { transportStatus } from '../../lib/transport-status.svelte.ts';
  import type { KeyModel, TransportModel } from './derive.ts';
  import type { ZoneView } from './takeid-entry.ts';
  import TakeIdZone from './TakeIdZone.svelte';

  interface Props {
    model: TransportModel;
    zone: ZoneView;
    /** A text field has focus: "Hotkeys paused while typing" (UI.md §0.6 Δ4). */
    typing?: boolean;
    ontake: () => void;
    onnextstep: () => void;
    ontakeandadvance: () => void;
    onout: () => void;
    onclearlayer: () => void;
    onclearall: () => void;
  }
  let { model, zone, typing = false, ontake, onnextstep, ontakeandadvance, onout, onclearlayer, onclearall }: Props = $props();

  const keys = $derived<[string, KeyModel, () => void][]>([
    ['next-step', model.nextStep, onnextstep],
    ['take-and-advance', model.takeAndAdvance, ontakeandadvance],
    ['out', model.out, onout],
  ]);
</script>

<div class="transport" data-testid="transport">
  <TakeIdZone view={zone} />
  <div class="divider"></div>

  <button type="button" class="key take" data-testid="key-take" disabled={model.take.disabled} onclick={ontake}>
    <span class="top">
      <span class="name take-name">{model.take.label}</span>
      {#if model.take.key}<kbd>{model.take.key}</kbd>{/if}
    </span>
    <span class="sub" data-testid="sub-take">{model.take.sub}</span>
  </button>

  {#each keys as [id, k, press] (id)}
    <button type="button" class="key" data-testid="key-{id}" disabled={k.disabled} onclick={press}>
      <span class="top">
        <span class="name">{k.label}</span>
        {#if k.key}<kbd>{k.key}</kbd>{/if}
      </span>
      <span class="sub" data-testid="sub-{id}">{k.sub}</span>
    </button>
  {/each}

  <div class="target" data-testid="target">
    <span class="label">{W.TARGET}</span>
    <span class="line1">{model.target.line1}</span>
    <span class="line2">{model.target.line2}</span>
    {#if transportStatus.title && transportStatus.generation === store.generation}
      <span role="status" data-testid="transport-status">{transportStatus.title}</span>
    {/if}
    {#if typing}
      <span class="paused" data-testid="hotkeys-paused">{W.HOTKEYS_ICON} {W.HOTKEYS_PAUSED}</span>
    {/if}
  </div>

  <div class="divider"></div>
  <button type="button" class="key clear" data-testid="key-clear-layer" disabled={model.clearLayer.disabled} onclick={onclearlayer}>
    <span class="top"><span class="name">{model.clearLayer.label}</span></span>
    <span class="sub" data-testid="sub-clear-layer">{model.clearLayer.sub}</span>
  </button>
  <button type="button" class="key clear" data-testid="key-clear-all" disabled={model.clearAll.disabled} onclick={onclearall}>
    <span class="top">
      <span class="name">{model.clearAll.label}</span>
      {#if model.clearAll.key}<kbd>{model.clearAll.key}</kbd>{/if}
    </span>
    <span class="sub" data-testid="sub-clear-all">{model.clearAll.sub}</span>
  </button>
</div>

<style>
  .transport {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--transport-height);
    flex: none;
    padding: 0 var(--space-5);
    background: var(--surface-1);
    border-top: 1px solid var(--border);
  }
  .divider {
    width: 2px;
    height: 80px;
    flex: none;
    margin: 0 4px 0 8px;
    background: var(--border-strong);
  }
  .key {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 6px;
    height: var(--transport-key-height);
    padding: 0 var(--space-4);
    text-align: left;
    flex: none;
  }
  .key:disabled .name,
  .key:disabled .sub,
  .key:disabled kbd {
    color: var(--text-3);
  }
  .top {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .name {
    font-size: var(--size-transport-key);
    font-weight: 700;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .take {
    min-width: var(--take-min-width);
  }
  .take-name {
    font-size: var(--size-take);
    letter-spacing: var(--tracking-take);
  }
  .take .sub {
    color: var(--take-sub);
  }
  .take kbd {
    color: var(--take-ink);
    border-color: rgba(0, 0, 0, 0.35);
  }
  .sub {
    font-size: var(--size-transport-sub);
    color: var(--text-2);
    white-space: nowrap;
  }
  kbd {
    padding: 1px 6px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-chip);
    font: inherit;
    font-size: var(--size-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .target {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
    padding: 0 var(--space-2);
  }
  .target .label {
    font-size: var(--size-label-small);
  }
  .line1 {
    font-size: var(--size-target);
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .line2 {
    font-size: var(--size-small);
    color: var(--text-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .paused {
    font-size: var(--size-small);
    color: var(--warn);
  }
  .clear {
    min-width: 140px;
  }
  /* Keep the locked key/zone sizes at smaller desktop widths. The readout and cuts
     wrap together; no control disappears beyond the window edge at 1280 × 720. */
  @media (max-width: 1750px) {
    .transport {
      height: auto;
      flex-wrap: wrap;
      padding-top: var(--space-2);
      padding-bottom: var(--space-2);
    }
    .target {
      flex-basis: calc(100% - 460px);
      min-width: 240px;
    }
  }
</style>
