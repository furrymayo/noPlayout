<script lang="ts">
  // A custom action's payload form (UI.md §2.10 (a) / D-032; rev 4 p.4; ADR 0140): the
  // schema's fields, "Empty fields are left unchanged. Goes to air at once. Hotkeys paused
  // while typing.", [Cancel Esc] [Set Enter]. Used as the popover above a strip chip and as
  // the inline form under a data-panel action button. Enter sends and closes (the shell's key
  // layer blurs the field and returns focus to the rundown at the same time); Esc cancels.
  // Only filled keys are sent; a 422 `errors[]` lands on its field by JSON pointer.
  import { shellActions } from '../../lib/actions.svelte.ts';
  import { ApiError } from '../../lib/api.ts';
  import { strip as W } from '../../wording/strip.ts';
  import SchemaForm from '../data/schema-form/SchemaForm.svelte';
  import { type GddProperty, fieldForPointer, fieldsOf, filledPayload, validateAll } from '../data/schema-form/model.ts';

  let {
    actionName,
    label,
    onAir = true,
    schema,
    send,
    onClose,
    inline = false,
  }: {
    /** "Set clock" */
    actionName: string;
    /** "10 Scorebug" */
    label: string;
    onAir?: boolean;
    schema: Record<string, unknown> | null;
    /** Sends the payload; throws `ApiError` on refusal. */
    send: (payload: Record<string, unknown>) => Promise<void>;
    onClose: () => void;
    inline?: boolean;
  } = $props();

  const fields = $derived(fieldsOf(schema as GddProperty | null));
  let values = $state<Record<string, unknown>>({});
  let errors = $state<Record<string, string>>({});
  let line = $state<string | null>(null);
  let busy = $state(false);
  let root = $state<HTMLElement | null>(null);

  function close() {
    onClose();
    shellActions.focusRundown?.();
  }

  $effect(() => {
    const el = root;
    el?.addEventListener('noplayout:inline-cancel', close);
    queueMicrotask(() => (el?.querySelector('input, select, textarea') as HTMLElement | null)?.focus());
    return () => el?.removeEventListener('noplayout:inline-cancel', close);
  });

  async function submit() {
    if (busy) return;
    const payload = filledPayload(fields, values);
    const local = validateAll(fields, payload);
    if (Object.keys(local).length) {
      errors = local;
      return;
    }
    busy = true;
    line = null;
    try {
      await send(payload);
      close();
    } catch (e) {
      if (e instanceof ApiError && e.errors.length) {
        const byField: Record<string, string> = {};
        for (const err of e.errors) {
          const key = fieldForPointer(err.path);
          if (key) byField[key] = err.message;
        }
        errors = byField;
        line = e.title;
      } else {
        line = e instanceof Error ? e.message : String(e);
      }
    } finally {
      busy = false;
    }
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.defaultPrevented || e.repeat || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Enter' && !e.shiftKey && !(e.target instanceof HTMLTextAreaElement)) {
      e.preventDefault();
      void submit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      close();
    }
  }
</script>

<div class="form" class:inline role="dialog" data-inline-dialog tabindex="-1" aria-label={W.ACTION_FORM_TITLE(actionName, label)} data-testid="action-form" bind:this={root} onkeydown={onKeydown}>
  <div class="title">
    <span>{W.ACTION_FORM_TITLE(actionName, label)}</span>
    {#if onAir}<span class="chip pgm">{W.ACTION_FORM_ON_AIR}</span>{/if}
  </div>
  <SchemaForm {fields} bind:values {errors} placeholder={W.ACTION_FORM_UNCHANGED} compact />
  <div class="note">{W.ACTION_FORM_NOTE}</div>
  {#if line}<div class="error-line">{line}</div>{/if}
  <div class="buttons">
    <button type="button" onclick={close}>{W.ACTION_FORM_CANCEL} <kbd>{W.ACTION_FORM_CANCEL_KEY}</kbd></button>
    <button type="button" class="primary" disabled={busy} onclick={() => void submit()} data-testid="action-send"
      >{W.ACTION_FORM_SEND(actionName)} <kbd>{W.ACTION_FORM_SEND_KEY}</kbd></button
    >
  </div>
</div>

<style>
  .form {
    width: 520px;
    max-width: calc(100vw - 48px);
    padding: 16px 18px;
    background: var(--surface-2);
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-panel);
    box-shadow: var(--dialog-shadow);
    font-size: var(--size-body);
    color: var(--text-2);
  }
  .form.inline {
    width: auto;
    box-shadow: none;
    background: var(--surface-1);
    margin-top: var(--space-2);
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 16px;
    font-weight: 700;
    color: var(--text);
    margin-bottom: 6px;
  }
  .chip.pgm {
    background: var(--tally-program);
    color: var(--tally-program-ink);
    height: 20px;
  }
  .note {
    font-size: 13.5px;
    color: var(--text-3);
    margin-top: 8px;
  }
  .error-line {
    margin-top: 6px;
    color: var(--error);
    font-size: var(--size-small);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 12px;
  }
  kbd {
    display: inline-block;
    padding: 0 5px;
    margin-left: 6px;
    border: 1px solid currentColor;
    border-radius: 4px;
    font: inherit;
    font-size: 11.5px;
    line-height: 17px;
    font-weight: 600;
    opacity: 0.75;
  }
</style>
