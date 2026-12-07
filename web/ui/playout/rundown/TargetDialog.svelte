<script lang="ts">
  // Item ⋯ → Target… (UI.md §2.2 A; m4-wording §2): channel and layer of one item, with
  // "{channel} has layers 1 to {n}." from settings. Saved as one `setTarget` edit.
  import { untrack } from 'svelte';
  import type { Channel, RundownItem, Target } from '../../lib/types.ts';
  import { shell as S } from '../../wording/shell.ts';
  import { itemLabel, playout as W } from '../../wording/playout.ts';
  import Modal from '../Modal.svelte';

  interface Props {
    item: RundownItem;
    channels: readonly Channel[];
    onsave: (target: Target) => void;
    onclose: () => void;
  }
  let { item, channels, onsave, onclose }: Props = $props();

  let channelId = $state(untrack(() => item.target.channelId));
  let layerText = $state(untrack(() => String(item.target.layer)));
  const channel = $derived(channels.find((c) => c.id === channelId) ?? null);
  const max = $derived(channel?.layers ?? 998);
  const layer = $derived(/^\d+$/.test(layerText.trim()) ? Number(layerText.trim()) : NaN);
  const valid = $derived(Number.isInteger(layer) && layer >= 1 && layer <= max);

  function save() {
    if (valid) onsave({ channelId, layer });
  }
</script>

<Modal title={W.TARGET_TITLE(itemLabel(item.takeId, item.name))} {onclose} onenter={save} width={460} testid="target-dialog">
  <div class="fields">
    <label>
      <span class="label">{W.TARGET_CHANNEL}</span>
      <select bind:value={channelId} data-testid="target-channel">
        {#each channels as c (c.id)}
          <option value={c.id}>{c.name}</option>
        {/each}
      </select>
    </label>
    <label>
      <span class="label">{W.TARGET_LAYER}</span>
      <input type="text" inputmode="numeric" class="num" bind:value={layerText} data-testid="target-layer" />
    </label>
  </div>
  {#if channel}
    <p class="help" class:error={!valid}>{W.TARGET_LAYERS_HELP(channel.name, channel.layers)}</p>
  {/if}
  {#snippet buttons()}
    <button type="button" onclick={onclose}>{S.BUTTON_CANCEL}</button>
    <button type="button" class="primary" disabled={!valid} data-testid="target-save" onclick={save}>{W.TARGET_SAVE}</button>
  {/snippet}
</Modal>

<style>
  .fields {
    display: grid;
    grid-template-columns: 1fr 120px;
    gap: var(--space-3);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .help {
    margin: var(--space-3) 0 0;
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .help.error {
    color: var(--error);
  }
</style>
