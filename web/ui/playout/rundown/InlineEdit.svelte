<script lang="ts">
  // An inline field in a rundown row (rename, Take ID). UI.md §2.7: Enter saves, Esc cancels.
  // The shell's capturing key listener blurs the field on Enter/Esc before this component
  // sees the key (ADR-D fieldCommit / fieldBlur), so the blur commit is deferred one tick and
  // a following Esc cancels it; leaving the field any other way commits.
  import { onDestroy, onMount, untrack } from 'svelte';

  interface Props {
    value: string;
    kind?: 'text' | 'number';
    width?: string;
    testid?: string;
    oncommit: (value: string) => void;
    oncancel: () => void;
  }
  let { value, kind = 'text', width = '100%', testid = 'inline-edit', oncommit, oncancel }: Props = $props();

  let text = $state(untrack(() => value));
  let input = $state<HTMLInputElement | null>(null);
  let done = false;
  let blurTimer: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => {
    done = true;
    clearTimeout(blurTimer);
  });

  onMount(() => {
    input?.focus();
    input?.select();
  });

  function commit() {
    if (done) return;
    done = true;
    oncommit(text);
  }

  function cancel() {
    if (done) return;
    done = true;
    oncancel();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      commit();
    } else if (e.key === 'Escape') {
      e.preventDefault();
      cancel();
    }
  }

  function onBlur() {
    blurTimer = setTimeout(commit, 0);
  }

  /** The owner keeps the editor open after a refused commit: let it be edited again. */
  export function reopen() {
    done = false;
    input?.focus();
    input?.select();
  }
</script>

<input
  bind:this={input}
  bind:value={text}
  type="text"
  inputmode={kind === 'number' ? 'numeric' : undefined}
  class:num={kind === 'number'}
  style:width={width}
  data-testid={testid}
  onkeydown={onKeydown}
  onblur={onBlur}
/>

<style>
  input {
    height: 30px;
    padding: 0 var(--space-2);
    font-size: var(--size-row-name);
  }
  input.num {
    text-align: right;
    font-weight: 700;
    font-size: var(--size-take-id);
  }
</style>
