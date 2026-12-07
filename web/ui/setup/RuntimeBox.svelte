<script lang="ts">
  // The one NDI-runtime box (UI.md §1.5, rev 4.1 §6; r4 p.12): the red box with its two
  // buttons while the runtime is missing, the neutral "Runtime found" line after Check again
  // finds it. Shared by the wizard (Outputs and Test steps), Settings → Outputs and Health.
  import {
    CHECK_AGAIN_BUTTON,
    GET_RUNTIME_BUTTON,
    RUNTIME_MISSING_TEXT,
    type RuntimeHealth,
    type RuntimeNotice,
    installUrl,
  } from '../health.ts';
  import { openExternal } from '../links.ts';

  interface Props {
    notice: RuntimeNotice;
    missing: RuntimeHealth | null;
    /** The neutral line after the runtime is found (each screen words it). */
    foundText: string;
    checkAgain: () => Promise<void>;
  }
  let { notice, missing, foundText, checkAgain }: Props = $props();

  let checking = $state(false);
  let checkError = $state<string | null>(null);

  // UI.md §1.5: the first sentence is the headline, the rest the body (r4 p.12).
  const [headline, ...rest] = RUNTIME_MISSING_TEXT.split(/(?<=\.)\s+/);
  const body = rest.join(' ');

  async function onCheckAgain() {
    checking = true;
    checkError = null;
    try {
      await checkAgain();
    } catch (e) {
      checkError = e instanceof Error ? e.message : String(e);
    } finally {
      checking = false;
    }
  }
</script>

{#if notice === 'missing' && missing}
  <div class="runtime missing" role="alert" data-testid="runtime-missing">
    <span class="light error">!</span>
    <div class="text">
      <p class="headline">{headline}</p>
      <p>{body}</p>
      {#if checkError}<p class="check-error">{checkError}</p>{/if}
    </div>
    <div class="actions">
      <button type="button" onclick={() => openExternal(installUrl(missing))}>{GET_RUNTIME_BUTTON}</button>
      <button type="button" onclick={onCheckAgain} disabled={checking}>{CHECK_AGAIN_BUTTON}</button>
    </div>
  </div>
{:else if notice === 'found'}
  <div class="runtime found" role="status" data-testid="runtime-found">
    <span class="light ok"></span>
    <p>{foundText}</p>
  </div>
{/if}

<style>
  .runtime {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-panel);
    margin-bottom: var(--space-5);
  }
  .runtime.missing {
    border: 1px solid var(--error);
    background: var(--error-tint);
  }
  .runtime.found {
    border: 1px solid var(--border);
    background: var(--surface-1);
  }
  .text {
    flex: 1;
  }
  p {
    margin: 0;
    color: var(--text-2);
  }
  .headline {
    color: var(--text);
    font-weight: 600;
  }
  .check-error {
    color: var(--error);
    font-size: var(--size-small);
  }
  .actions {
    display: flex;
    gap: var(--space-2);
  }
  .actions button {
    height: var(--control-height-dialog);
    padding: 0 var(--space-4);
    font-size: var(--size-body);
    font-weight: 600;
  }
</style>
