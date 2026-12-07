<script lang="ts">
  // The 4-step stepper (UI.md §1; r4 p.12): a done step shows ✓ in the neutral state colour
  // and its result ("Format · 1080p59.94"), the current step a blue numbered circle.
  import type { Settings } from '../lib/types.ts';
  import { setup as W } from '../wording/setup.ts';
  import { STEPS, type Step, stepIndex, stepLabel, stepResult } from './wizard.ts';

  interface Props {
    step: Step;
    doc: Settings;
  }
  let { step, doc }: Props = $props();
  const current = $derived(stepIndex(step));
</script>

<ol class="stepper" data-testid="stepper">
  {#each STEPS as s, i (s)}
    {@const done = i < current}
    {@const result = done ? stepResult(doc, s) : null}
    <li class:done class:current={i === current}>
      <span class="circle">{done ? '✓' : i + 1}</span>
      <span class="name">{result ? W.STEP_DONE(stepLabel(s), result) : stepLabel(s)}</span>
      {#if i < STEPS.length - 1}<span class="line"></span>{/if}
    </li>
  {/each}
</ol>

<style>
  .stepper {
    display: flex;
    align-items: center;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: 1;
    color: var(--text-3);
    font-weight: 600;
  }
  li:last-child {
    flex: 0;
  }
  .circle {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    border: 1px solid var(--border-strong);
    font-size: var(--size-small);
    flex: none;
  }
  li.done {
    color: var(--text-2);
  }
  li.done .circle {
    color: var(--ok);
    border-color: var(--ok);
  }
  li.current {
    color: var(--text);
  }
  li.current .circle {
    background: var(--focus);
    border-color: var(--focus);
    color: var(--focus-ink);
  }
  .name {
    white-space: nowrap;
  }
  .line {
    flex: 1;
    height: 1px;
    background: var(--border-strong);
    margin: 0 var(--space-4);
  }
</style>
