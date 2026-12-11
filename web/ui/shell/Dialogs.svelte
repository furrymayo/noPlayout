<script lang="ts">
  // The modal layer (ADR 0131 / ADR-E): renders the head of the dialog queue. Enter presses
  // the default button, Esc the cancel button (UI.md §0.6 "Esc in a dialog closes the
  // dialog"); the default button has the standard blue focus ring, never a light fill.
  import { cancelButton, closeDialog, defaultButton, ui } from '../lib/ui.svelte.ts';

  const dialog = $derived(ui.dialogs[0] ?? null);
  let value = $state('');
  let inputEl = $state<HTMLInputElement | null>(null);
  let dialogEl = $state<HTMLDivElement | null>(null);
  let restoreTarget: HTMLElement | null = null;

  function focusDefault() {
    if (!dialogEl || !dialog) return;
    const button = defaultButton(dialog);
    const target = inputEl ?? (button ? dialogEl.querySelector<HTMLElement>(`[data-testid="dialog-button-${button.id}"]`) : null) ?? dialogEl;
    target.focus();
    inputEl?.select();
  }

  $effect(() => {
    const current = dialog;
    const el = dialogEl;
    if (!current) {
      const target = restoreTarget;
      restoreTarget = null;
      queueMicrotask(() => { if (ui.dialogs.length === 0 && target?.isConnected) target.focus(); });
      return;
    }
    if (!el) return;
    if (!restoreTarget) restoreTarget = document.activeElement as HTMLElement | null;
    value = current.input?.value ?? '';
    queueMicrotask(() => { if (ui.dialogs[0]?.id === current.id) focusDefault(); });
  });

  function onFocusin(e: FocusEvent) {
    if (dialog && dialogEl && e.target instanceof Node && !dialogEl.contains(e.target)) focusDefault();
  }

  function press(id: string) {
    if (!dialog) return;
    closeDialog(dialog.id, { button: id, value: dialog.input ? value : undefined });
  }

  function onKeydown(e: KeyboardEvent) {
    if (!dialog || e.defaultPrevented) return;
    if (e.key === 'Tab' && dialogEl) {
      const fields = [...dialogEl.querySelectorAll<HTMLElement>('input:not([disabled]), button:not([disabled]), [tabindex="0"]')];
      const index = fields.indexOf(document.activeElement as HTMLElement);
      const next = e.shiftKey ? (index <= 0 ? fields.length - 1 : index - 1) : (index + 1) % fields.length;
      e.preventDefault(); e.stopPropagation();
      (fields[next] ?? dialogEl).focus();
    } else if (e.key === 'Escape') {
      const c = cancelButton(dialog);
      if (c) {
        e.preventDefault();
        e.stopPropagation();
        press(c.id);
      }
    } else if (e.key === 'Enter') {
      e.preventDefault();
      e.stopPropagation();
      if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
      const d = defaultButton(dialog);
      if (d) press(d.id);
    }
  }
</script>

<svelte:window onfocusin={onFocusin} />

{#if dialog}
  <div class="scrim" role="presentation" onclick={() => { const c = cancelButton(dialog); if (c) press(c.id); }}></div>
  <div
    bind:this={dialogEl}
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
          class:default-button={b.isDefault}
          class:danger={b.danger}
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
  .buttons .danger { border-color:var(--error); color:var(--error); background:var(--surface-2); }
  .buttons .default-button { border-color:var(--border); outline:2px solid var(--focus); outline-offset:-2px; }
  .buttons button {
    height: var(--control-height-dialog);
    padding: 0 var(--space-5);
    font-size: var(--size-body);
    font-weight: 600;
  }
</style>
