<script lang="ts">
  // The restore prompt (UI.md §2.6 item 1; visual mockup 06-restore-prompt): modal before
  // Playout, lists what goes back to air per channel ("Main · 10 Scorebug · step 1"), Enter =
  // Restore (D-007), Start clear is one click; the rundown and data are restored either way.
  // It must be answered: Esc does nothing (every other request answers `busy` until then).
  import type { RestoreOffer } from '../lib/types.ts';
  import { playout as W } from '../wording/playout.ts';
  import Modal from './Modal.svelte';

  interface Props {
    offer: RestoreOffer;
    channelName: (id: string) => string;
    onanswer: (accept: boolean) => void | Promise<void>;
  }
  let { offer, channelName, onanswer }: Props = $props();

  let answered = $state(false);

  async function answer(accept: boolean) {
    if (answered) return;
    answered = true;
    try {
      await onanswer(accept);
    } finally {
      answered = false;
    }
  }
</script>

<Modal title={W.RESTORE_TITLE} onenter={() => answer(true)} width={720} testid="restore-prompt">
  <table class="list" data-testid="restore-list">
    <tbody>
      {#each offer.channels as ch (ch.channel)}
        {#each ch.instances as inst (inst.instanceId)}
          <tr data-testid="restore-row">
            <td class="channel">{channelName(ch.channel)}</td>
            <td class="item">
              {#if inst.takeId !== undefined}<span class="num takeid">{inst.takeId}</span>{/if}
              <span class="name">{inst.takeId !== undefined ? inst.label.replace(/^\d+\s+/, '') : inst.label}</span>
            </td>
            <td class="step">{inst.step !== null ? `· ${W.RESTORE_STEP(inst.step)}` : ''}</td>
          </tr>
        {/each}
        {#if ch.note}
          <tr class="note-row" data-testid="restore-note">
            <td class="channel">{channelName(ch.channel)}</td>
            <td class="note" colspan="2">{ch.note}</td>
          </tr>
        {/if}
      {/each}
    </tbody>
  </table>
  <p class="footer">{W.RESTORE_FOOTER}</p>
  {#snippet buttons()}
    <button type="button" data-testid="restore-start-clear" onclick={() => answer(false)}>{W.RESTORE_START_CLEAR}</button>
    <button type="button" class="take" data-testid="restore-accept" data-autofocus onclick={() => answer(true)}>
      {W.RESTORE}
      <kbd>{W.RESTORE_KEY}</kbd>
    </button>
  {/snippet}
</Modal>

<style>
  .list {
    width: 100%;
    border-collapse: collapse;
    margin-top: var(--space-2);
    background: var(--surface-1);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }
  td {
    padding: 10px var(--space-4);
    border-bottom: 1px solid var(--border);
    font-size: var(--size-body);
  }
  tr:last-child td {
    border-bottom: none;
  }
  .channel {
    width: 140px;
    color: var(--text-2);
  }
  .takeid {
    font-weight: 700;
    margin-right: var(--space-2);
  }
  .name {
    font-weight: 600;
  }
  .step {
    color: var(--text-2);
    white-space: nowrap;
  }
  .note {
    color: var(--warn);
  }
  .footer {
    margin: var(--space-4) 0 0;
    color: var(--text-2);
    font-size: var(--size-small);
  }
  kbd {
    margin-left: var(--space-2);
    padding: 1px 6px;
    border: 1px solid rgba(0, 0, 0, 0.35);
    border-radius: var(--radius-chip);
    font: inherit;
    font-size: var(--size-small);
    font-weight: 600;
  }
</style>
