<script lang="ts">
  // The modal layer (ADR 0131 / ADR-E): renders the head of the dialog queue. Enter presses
  // the default button, Esc the cancel button (UI.md §0.6 "Esc in a dialog closes the
  // dialog"); the default button uses the `--take` fill (tokens "Buttons").
  import { cancelButton, closeDialog, defaultButton, ui } from '../lib/ui.svelte.ts';

  const dialog = $derived(ui.dialogs[0] ?? null);
  let value = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);
  let dialogId = $state<number | null>(null);

  $effect(() => {
    if (dialog && dialog.id !== dialogId) {
      dialogId = dialog.id;
      value = dialog.input?.value ?? '';
      queueMicrotask(() => inputEl?.select());
    }
  });

  function press(id: string) {
    if (!dialog) return;
    closeDialog(dialog.id, { button: id, value: dialog.input ? value : undefined });
  }

  function onKeydown(e: KeyboardEvent) {
    if (!dialog) return;
    if (e.key === 'Escape') {
      const c = cancelButton(dialog);
      if (c) {
        e.preventDefault();
        e.stopPropagation();
        press(c.id);
      }
    } else if (e.key === 'Enter') {
      const d = defaultButton(dialog);
      if (d) {
        e.preventDefault();
        e.stopPropagation();
        press(d.id);
      }
    }
  }
</script>

{#if dialog}
  <div class="scrim" role="presentation" onclick={() => { const c = cancelButton(dialog); if (c) press(c.id); }}></div>
  <div
    class="dialog"
    role="dialog"
    aria-modal="true"
    aria-labelledby="dialog-title-{dialog.id}"
    data-testid="dialog"
    tabindex="-1"
    onkeydown={onKeydown}
  >
    <h2 id="dialog-title-{dialog.id}">{dialog.title}</h2>
    {#each dialog.body ?? [] as line, i (i)}
      <p>{line}</p>
    {/each}
    {#if dialog.input}
      <label class="field">
        <span class="label">{dialog.input.label}</span>
        <input type="text" bind:value bind:this={inputEl} placeholder={dialog.input.placeholder ?? ''} />
      </label>
    {/if}
    {#if dialog.footer}
      <p class="footer">{dialog.footer}</p>
    {/if}
    <div class="buttons">
      {#each dialog.buttons as b (b.id)}
        <button
          type="button"
          class:take={b.isDefault && !b.primary}
          class:primary={b.primary}
          data-testid="dialog-button-{b.id}"
          onclick={() => press(b.id)}>{b.label}</button
        >
      {/each}
    </div>
  </div>
{/if}

<style>
  .scrim {
    z-index: 50;
  }
  .dialog {
    position: fixed;
    z-index: 51;
    left: 50%;
    top: 40%;
    transform: translate(-50%, -50%);
    width: min(560px, calc(100vw - 48px));
    padding: var(--space-6);
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-dialog);
    box-shadow: var(--dialog-shadow);
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--size-panel-title);
    font-weight: 600;
  }
  p {
    margin: 0 0 var(--space-2);
    color: var(--text);
  }
  .footer {
    color: var(--text-2);
    font-size: var(--size-small);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin: var(--space-3) 0;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-5);
  }
  .buttons button {
    height: var(--control-height-dialog);
    padding: 0 var(--space-5);
    font-size: var(--size-body);
    font-weight: 600;
  }
</style>
