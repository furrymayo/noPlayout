<script lang="ts">
  // Renumber… (UI.md §2.7; m4-wording §2): group ⋯ or show menu. Start at, Step, the
  // show-level grouping choice, the engine's GAP-E4 preview once the route exists,
  // the Stream Deck warning, and “Renumber 6 items”. Ctrl+Z undoes.
  import { untrack } from 'svelte';
  import { ROUTES, type RouteKey } from '../../lib/routes.ts';
  import { ApiError, call } from '../../lib/api.ts';
  import type { RenumberPreview, RenumberScope, Show } from '../../lib/types.ts';
  import { shell as S } from '../../wording/shell.ts';
  import { playout as W } from '../../wording/playout.ts';
  import Modal from '../Modal.svelte';
  import { edit } from '../actions.ts';
  import { type RenumberForm, defaultForm, itemsInScope, toEdit, validForm } from './renumber.ts';

  interface Props {
    scope: RenumberScope;
    doc: Show;
    onclose: () => void;
  }
  let { scope, doc, onclose }: Props = $props();

  const groupName = $derived(scope === 'show' ? null : (doc.groups.find((g) => g.id === scope.group)?.name ?? ''));
  const count = $derived(itemsInScope(scope, doc).length);
  const initialForm = untrack(() => defaultForm(scope, doc));
  let startText = $state(String(initialForm.start));
  let stepText = $state(String(initialForm.step));
  let grouping = $state(initialForm.grouping);
  const form = $derived<RenumberForm>({
    scope,
    start: /^\d+$/.test(startText.trim()) ? Number(startText.trim()) : NaN,
    step: /^\d+$/.test(stepText.trim()) ? Number(stepText.trim()) : NaN,
    grouping,
  });
  const valid = $derived(validForm(form, count));

  /** GAP-E4: absent route means absent preview, never a simulated engine result. */
  let engineMessage = $state<string | null>(null);
  let previewError = $state<string | null>(null);
  let previewReady = $state(false);
  const previewKey = 'rundownRenumberPreview';
  const enginePreview = previewKey in ROUTES;
  $effect(() => {
    engineMessage = null;
    previewError = null;
    previewReady = false;
    if (!enginePreview || !valid) return;
    const body = toEdit(form);
    let live = true;
    call<RenumberPreview>(previewKey as unknown as RouteKey, { body })
      .then((r) => {
        if (live) {
          engineMessage = r.body.message ?? null;
          previewReady = true;
        }
      })
      .catch((e) => {
        if (live) previewError = e instanceof ApiError ? e.title : null;
      });
    return () => {
      live = false;
    };
  });
  // TODO(M4-U0-engine): GAP-E4. Do not pretend a local arithmetic range checked collisions.
  const preview = $derived(engineMessage);
  const canRenumber = $derived(valid && (!enginePreview || previewReady));

  let busy = $state(false);
  async function renumber() {
    if (!canRenumber || busy) return;
    busy = true;
    try {
      const change = await edit(toEdit(form));
      if (change) onclose();
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={groupName === null ? W.RENUMBER_TITLE_SHOW : W.RENUMBER_TITLE_GROUP(groupName)} {onclose} onenter={renumber} width={520} testid="renumber-dialog">
  <div class="fields">
    <label>
      <span class="label">{W.RENUMBER_START}</span>
      <input type="text" inputmode="numeric" class="num" bind:value={startText} data-testid="renumber-start" />
    </label>
    <label>
      <span class="label">{W.RENUMBER_STEP}</span>
      <input type="text" inputmode="numeric" class="num" bind:value={stepText} data-testid="renumber-step" />
    </label>
  </div>
  {#if scope === 'show'}
    <div class="choice" role="radiogroup">
      <label><input type="radio" value="continuous" bind:group={grouping} /> {W.RENUMBER_CONTINUOUS}</label>
      <label><input type="radio" value="tens" bind:group={grouping} /> {W.RENUMBER_TENS}</label>
      <label><input type="radio" value="hundreds" bind:group={grouping} /> {W.RENUMBER_HUNDREDS}</label>
    </div>
  {/if}
  {#if preview}
    <p class="preview" data-testid="renumber-preview">{preview}</p>
  {/if}
  {#if previewError}<p class="error" role="alert">{previewError}</p>{/if}
  <p class="warning">{W.RENUMBER_WARNING}</p>
  {#snippet buttons()}
    <button type="button" onclick={onclose}>{S.BUTTON_CANCEL}</button>
    <button type="button" class="primary" disabled={!canRenumber || busy} data-testid="renumber-go" onclick={renumber}>{W.RENUMBER_BUTTON(count)}</button>
  {/snippet}
</Modal>

<style>
  .fields {
    display: grid;
    grid-template-columns: 120px 120px;
    gap: var(--space-3);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .choice {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }
  .choice label {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
  }
  .choice input {
    height: auto;
  }
  .preview {
    margin: var(--space-4) 0 0;
    font-weight: 600;
  }
  .error {
    color: var(--error);
  }
  .warning {
    margin: var(--space-2) 0 0;
    color: var(--text-2);
    font-size: var(--size-small);
  }
</style>
