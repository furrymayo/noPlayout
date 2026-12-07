<script lang="ts">
  // The "CUE BY TAKE ID" zone (tokens rev 2 "Take ID zone"; UI.md §2.7): a 280 px zone with the
  // 84 × 64 number box and a 3-line message, in one of five states. It is not a text field:
  // clicking it never pauses hotkeys. Everything shown comes from the `ZoneView` the entry
  // state machine derives.
  import { takeid as W } from '../../wording/takeid.ts';
  import type { ZoneView } from './takeid-entry.ts';

  interface Props {
    view: ZoneView;
  }
  let { view }: Props = $props();

  const check = $derived(view.status.startsWith('✓ '));
  const statusText = $derived(check ? view.status.slice(2) : view.status);
</script>

<div class="takeid" data-testid="takeid-zone" data-tone={view.tone}>
  <span class="label">{W.LABEL}</span>
  <div class="zone {view.tone}">
    <div class="box num" data-testid="takeid-box">{view.box}</div>
    <div class="lines">
      <div class="status" data-testid="takeid-status">
        {#if view.tone === 'error'}<span class="light error">!</span>{/if}
        {#if check}<span class="check">✓</span>{/if}
        {statusText}
      </div>
      <div class="name" data-testid="takeid-name">{view.name}</div>
      <div class="hint" class:warn={view.hintWarn} data-testid="takeid-hint">{view.hint}</div>
    </div>
  </div>
</div>

<style>
  .takeid {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: var(--takeid-zone-width);
    flex: none;
  }
  .label {
    font-size: var(--size-label-small);
  }
  .zone {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: calc(var(--takeid-box-height) + 2 * 6px);
    padding: 5px;
    border: 1px dashed transparent;
    border-radius: var(--radius-panel);
  }
  .zone.pending {
    border-color: var(--warn);
    background: var(--warn-tint);
  }
  .zone.error {
    border-color: var(--error);
    background: var(--error-tint);
  }
  .box {
    display: flex;
    align-items: center;
    justify-content: center;
    width: var(--takeid-box-width);
    height: var(--takeid-box-height);
    flex: none;
    border: 2px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: var(--bg);
    font-size: var(--size-zone-box);
    font-weight: 700;
    color: var(--text-3);
  }
  .pending .box {
    border-color: var(--warn);
    color: var(--warn);
  }
  .error .box {
    border-color: var(--error);
    color: var(--error);
  }
  .lines {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
    line-height: 1.25;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--size-zone-status);
    font-weight: 600;
    color: var(--text-2);
  }
  .pending .status {
    color: var(--warn);
  }
  .error .status {
    color: var(--error);
  }
  .cued .status {
    color: var(--text);
  }
  .check {
    color: var(--tally-preview);
  }
  .name {
    font-size: var(--size-zone-name);
    color: var(--text);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hint {
    font-size: var(--size-zone-hint);
    color: var(--text-2);
  }
  .hint.warn {
    color: var(--warn);
  }
</style>
